// Derived from Genoryn Krypton (krypton-p2p/src/session.rs); see NOTICE.

//! Post-quantum hybrid handshake and encrypted framing.
//!
//! ```text
//! initiator -> responder: magic[4] | version u16 | X25519 public[32] | ML-KEM-768 encapsulation key[1184]
//! responder -> initiator: magic[4] | version u16 | X25519 public[32] | ML-KEM-768 ciphertext[1088]
//! ```
//!
//! Both sides derive directional ChaCha20-Poly1305 keys from both shared
//! secrets and the full transcript, so recorded traffic stays confidential
//! against a future quantum computer and against a break of either primitive.
//!
//! Changes from upstream (see `docs/known-reference-findings.md`):
//!
//! * The first six bytes (magic, version) are read and checked on their own,
//!   under a short timeout, before anything else is read or allocated and
//!   before any cryptographic operation. Upstream read the whole hello,
//!   ML-KEM key included, before it looked at the magic, and never compared
//!   the version.
//! * Each direction rekeys deterministically every [`REKEY_INTERVAL`] frames.
//! * The frame length prefix is authenticated as associated data, the frame
//!   body is read as it arrives instead of being allocated up front, and a
//!   failed session cannot be used again.
//!
//! The handshake uses ephemeral keys only. It gives confidentiality and
//! integrity against a passive observer. It does **not** prove who the peer
//! is: an active attacker in the path can run the handshake with each side.
//! Consensus never depends on peer identity.

use crate::tags;
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce, Tag};
use fips203::ml_kem_768;
use fips203::traits::{Decaps, Encaps, KeyGen, SerDes};
use parking_lot::Mutex;
use qubiqoin_crypto::hash::{tagged, tagged_parts};
use rand_core::{OsRng, RngCore};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use zeroize::Zeroizing;

/// The transport version this implementation speaks.
pub const PROTOCOL_VERSION: u16 = 2;
/// The oldest transport version this implementation accepts.
pub const MIN_PROTOCOL_VERSION: u16 = 2;
/// Bytes of magic and version at the start of each handshake message.
pub const PREFIX_LEN: usize = 6;
/// Largest frame plaintext any session accepts.
pub const MAX_FRAME: usize = 8 * 1024 * 1024;
/// Poly1305 tag appended to every frame.
pub const TAG_LEN: usize = 16;
/// Frames sent under one key before that direction rekeys.
pub const REKEY_INTERVAL: u64 = 1 << 20;
/// The initiator's handshake message.
pub const INITIATOR_HELLO_LEN: usize = PREFIX_LEN + 32 + ml_kem_768::EK_LEN;
/// The responder's handshake message.
pub const RESPONDER_HELLO_LEN: usize = PREFIX_LEN + 32 + ml_kem_768::CT_LEN;

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("timed out waiting for {0}")]
    Timeout(&'static str),
    #[error("peer is on another network")]
    WrongNetwork,
    #[error("peer speaks unsupported transport version {0}")]
    UnsupportedVersion(u16),
    #[error("handshake failed: {0}")]
    Crypto(&'static str),
    #[error("frame of {len} bytes exceeds the limit of {max}")]
    FrameTooLarge { len: usize, max: usize },
    #[error("frame is shorter than its authentication tag")]
    FrameTooSmall,
    #[error("frame authentication failed")]
    Auth,
    #[error("frame counter exhausted")]
    CounterExhausted,
    #[error("session is closed")]
    Closed,
}

/// Parameters of a handshake.
#[derive(Debug, Clone)]
pub struct HandshakeConfig {
    pub magic: [u8; 4],
    /// How long the six-byte prefix may take to arrive.
    pub prefix_timeout: Duration,
    /// How long the rest of the handshake may take.
    pub handshake_timeout: Duration,
    /// Largest frame plaintext, at most [`MAX_FRAME`].
    pub max_frame: usize,
}

impl HandshakeConfig {
    pub fn new(magic: [u8; 4]) -> Self {
        Self {
            magic,
            prefix_timeout: Duration::from_secs(3),
            handshake_timeout: Duration::from_secs(10),
            max_frame: MAX_FRAME,
        }
    }
}

/// Counters of handshake work, for monitoring and for proving in tests that a
/// connection refused at its prefix cost no key-encapsulation work.
#[derive(Debug, Default)]
pub struct HandshakeStats {
    /// ML-KEM key generations, encapsulations and decapsulations.
    pub kem_ops: AtomicU64,
    /// Handshakes refused at the six-byte prefix (magic or version).
    pub prefix_rejected: AtomicU64,
    /// Handshakes that produced a session.
    pub completed: AtomicU64,
}

fn check_prefix(prefix: &[u8; PREFIX_LEN], magic: &[u8; 4]) -> Result<u16, SessionError> {
    if prefix[..4] != magic[..] {
        return Err(SessionError::WrongNetwork);
    }
    let version = u16::from_le_bytes([prefix[4], prefix[5]]);
    if !(MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&version) {
        return Err(SessionError::UnsupportedVersion(version));
    }
    Ok(version)
}

fn prefix(magic: &[u8; 4]) -> [u8; PREFIX_LEN] {
    let v = PROTOCOL_VERSION.to_le_bytes();
    [magic[0], magic[1], magic[2], magic[3], v[0], v[1]]
}

/// One direction's key, frame counter and rekeying state.
struct FrameKey {
    key: Zeroizing<[u8; 32]>,
    cipher: ChaCha20Poly1305,
    /// Frames processed under `key`. Always below `interval`.
    counter: u64,
    /// How many times this direction has rekeyed.
    epoch: u64,
    interval: u64,
}

impl FrameKey {
    fn new(key: Zeroizing<[u8; 32]>, interval: u64) -> Self {
        let cipher = ChaCha20Poly1305::new(key.as_ref().into());
        Self {
            key,
            cipher,
            counter: 0,
            epoch: 0,
            interval: interval.max(1),
        }
    }

    fn nonce(&self) -> Nonce {
        let mut n = [0u8; 12];
        n[4..].copy_from_slice(&self.counter.to_le_bytes());
        Nonce::from(n)
    }

    /// Counts one frame. After `interval` frames the key becomes
    /// `H("Qubiqoin/p2p/rekey/v1", key)` and the counter returns to zero, so
    /// a counter never repeats under one key and can never wrap.
    fn advance(&mut self) -> Result<(), SessionError> {
        self.counter = self
            .counter
            .checked_add(1)
            .ok_or(SessionError::CounterExhausted)?;
        if self.counter >= self.interval {
            let epoch = self
                .epoch
                .checked_add(1)
                .ok_or(SessionError::CounterExhausted)?;
            let next = Zeroizing::new(tagged(tags::REKEY, self.key.as_ref()));
            self.cipher = ChaCha20Poly1305::new(next.as_ref().into());
            self.key = next;
            self.epoch = epoch;
            self.counter = 0;
        }
        Ok(())
    }

    /// `u32 length | ciphertext | tag`, with the length authenticated.
    fn seal(&mut self, payload: &[u8]) -> Result<Vec<u8>, SessionError> {
        let len = (payload.len() + TAG_LEN) as u32;
        let mut out = Vec::with_capacity(4 + payload.len() + TAG_LEN);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(payload);
        let (head, body) = out.split_at_mut(4);
        let tag = self
            .cipher
            .encrypt_in_place_detached(&self.nonce(), head, body)
            .map_err(|_| SessionError::Crypto("encrypt"))?;
        out.extend_from_slice(&tag);
        self.advance()?;
        Ok(out)
    }

    /// Decrypts `body` (ciphertext and tag) in place and returns the plaintext.
    fn open(&mut self, len_prefix: &[u8; 4], mut body: Vec<u8>) -> Result<Vec<u8>, SessionError> {
        if body.len() < TAG_LEN {
            return Err(SessionError::FrameTooSmall);
        }
        let split = body.len() - TAG_LEN;
        let mut tag = [0u8; TAG_LEN];
        tag.copy_from_slice(&body[split..]);
        let tag = Tag::from(tag);
        body.truncate(split);
        self.cipher
            .decrypt_in_place_detached(&self.nonce(), len_prefix, &mut body, &tag)
            .map_err(|_| SessionError::Auth)?;
        self.advance()?;
        Ok(body)
    }
}

pub struct SendHalf {
    w: OwnedWriteHalf,
    keys: FrameKey,
    max_frame: usize,
    dead: bool,
}

pub struct RecvHalf {
    r: OwnedReadHalf,
    keys: FrameKey,
    max_frame: usize,
    dead: bool,
}

impl SendHalf {
    /// Encrypts and writes one frame. After any error the half is closed.
    pub async fn send(&mut self, payload: &[u8]) -> Result<(), SessionError> {
        if self.dead {
            return Err(SessionError::Closed);
        }
        if payload.len() > self.max_frame {
            return Err(SessionError::FrameTooLarge {
                len: payload.len(),
                max: self.max_frame,
            });
        }
        let res = async {
            let frame = self.keys.seal(payload)?;
            self.w.write_all(&frame).await?;
            Ok(())
        }
        .await;
        if res.is_err() {
            self.dead = true;
        }
        res
    }

    /// Rekeys performed so far in this direction.
    pub fn epoch(&self) -> u64 {
        self.keys.epoch
    }

    /// Shuts the write side down so the peer sees the end of the stream.
    pub async fn shutdown(&mut self) {
        self.dead = true;
        let _ = self.w.shutdown().await;
    }
}

impl RecvHalf {
    /// Reads and decrypts one frame.
    ///
    /// The four-byte length is checked against the frame limit before any
    /// buffer for the body exists, and the body buffer then grows only as
    /// bytes arrive: a peer that announces a large frame and sends nothing
    /// makes this node hold nothing. After any error (an authentication
    /// failure included) the half is closed and every later call fails.
    ///
    /// Not cancel-safe: a caller that drops this future must close the
    /// connection.
    pub async fn recv(&mut self) -> Result<Vec<u8>, SessionError> {
        if self.dead {
            return Err(SessionError::Closed);
        }
        let res = self.recv_inner().await;
        if res.is_err() {
            self.dead = true;
        }
        res
    }

    async fn recv_inner(&mut self) -> Result<Vec<u8>, SessionError> {
        let mut len = [0u8; 4];
        self.r.read_exact(&mut len).await?;
        let n = u32::from_le_bytes(len) as usize;
        if n < TAG_LEN {
            return Err(SessionError::FrameTooSmall);
        }
        if n - TAG_LEN > self.max_frame {
            return Err(SessionError::FrameTooLarge {
                len: n - TAG_LEN,
                max: self.max_frame,
            });
        }
        let mut body = Vec::new();
        let got = (&mut self.r).take(n as u64).read_to_end(&mut body).await?;
        if got != n {
            return Err(SessionError::Io(std::io::ErrorKind::UnexpectedEof.into()));
        }
        self.keys.open(&len, body)
    }

    /// Changes the largest frame this half accepts (never above [`MAX_FRAME`]).
    pub fn set_max_frame(&mut self, max: usize) {
        self.max_frame = max.min(MAX_FRAME);
    }

    /// Rekeys performed so far in this direction.
    pub fn epoch(&self) -> u64 {
        self.keys.epoch
    }
}

/// An established encrypted session.
pub struct Session {
    pub send: SendHalf,
    pub recv: RecvHalf,
    /// The transport version both sides speak.
    pub version: u16,
    /// A public identifier bound to the keys and the transcript. Both ends
    /// compute the same value. It is not a secret and not an authentication.
    pub id: [u8; 32],
}

struct Keys {
    i2r: Zeroizing<[u8; 32]>,
    r2i: Zeroizing<[u8; 32]>,
    id: [u8; 32],
}

fn derive(ss_m: &[u8], ss_x: &[u8], transcript: &[u8]) -> Keys {
    let base = Zeroizing::new(tagged_parts(tags::KDF, &[ss_m, ss_x, transcript]));
    Keys {
        i2r: Zeroizing::new(tagged_parts(tags::KEY_I2R, &[base.as_ref()])),
        r2i: Zeroizing::new(tagged_parts(tags::KEY_R2I, &[base.as_ref()])),
        id: tagged_parts(tags::SESSION_ID, &[base.as_ref()]),
    }
}

fn x25519_ephemeral() -> (x25519_dalek::StaticSecret, [u8; 32]) {
    let mut e = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(e.as_mut());
    let secret = x25519_dalek::StaticSecret::from(*e);
    let public = x25519_dalek::PublicKey::from(&secret).to_bytes();
    (secret, public)
}

fn x25519_shared(
    secret: &x25519_dalek::StaticSecret,
    peer: [u8; 32],
) -> Result<Zeroizing<[u8; 32]>, SessionError> {
    let shared = secret.diffie_hellman(&x25519_dalek::PublicKey::from(peer));
    if !shared.was_contributory() {
        return Err(SessionError::Crypto("X25519 public key of low order"));
    }
    Ok(Zeroizing::new(shared.to_bytes()))
}

fn build(
    s: TcpStream,
    send_key: Zeroizing<[u8; 32]>,
    recv_key: Zeroizing<[u8; 32]>,
    id: [u8; 32],
    version: u16,
    cfg: &HandshakeConfig,
    rekey_interval: u64,
) -> Session {
    let (r, w) = s.into_split();
    let max_frame = cfg.max_frame.min(MAX_FRAME);
    Session {
        send: SendHalf {
            w,
            keys: FrameKey::new(send_key, rekey_interval),
            max_frame,
            dead: false,
        },
        recv: RecvHalf {
            r,
            keys: FrameKey::new(recv_key, rekey_interval),
            max_frame,
            dead: false,
        },
        version,
        id,
    }
}

/// Runs the handshake as the side that opened the connection.
pub async fn initiate(
    s: TcpStream,
    cfg: &HandshakeConfig,
    stats: &HandshakeStats,
) -> Result<Session, SessionError> {
    initiate_with_interval(s, cfg, stats, REKEY_INTERVAL).await
}

/// Runs the handshake as the side that accepted the connection.
pub async fn respond(
    s: TcpStream,
    cfg: &HandshakeConfig,
    stats: &HandshakeStats,
) -> Result<Session, SessionError> {
    respond_with_interval(s, cfg, stats, REKEY_INTERVAL).await
}

/// As [`initiate`] with another rekey interval. Private to the crate: the
/// interval is a protocol constant, and only tests shorten it.
pub(crate) async fn initiate_with_interval(
    mut s: TcpStream,
    cfg: &HandshakeConfig,
    stats: &HandshakeStats,
    rekey_interval: u64,
) -> Result<Session, SessionError> {
    let res = tokio::time::timeout(cfg.handshake_timeout, async {
        let (eph, eph_pub) = x25519_ephemeral();
        stats.kem_ops.fetch_add(1, Ordering::Relaxed);
        let (ek, dk) =
            ml_kem_768::KG::try_keygen().map_err(|_| SessionError::Crypto("ML-KEM keygen"))?;
        let mut hello = Vec::with_capacity(INITIATOR_HELLO_LEN + RESPONDER_HELLO_LEN);
        hello.extend_from_slice(&prefix(&cfg.magic));
        hello.extend_from_slice(&eph_pub);
        hello.extend_from_slice(&ek.into_bytes());
        s.write_all(&hello).await?;

        // The reply's prefix first, alone: nothing else is read and the
        // decapsulation key is not touched for a peer on another network.
        let mut reply_prefix = [0u8; PREFIX_LEN];
        s.read_exact(&mut reply_prefix).await?;
        let peer_version = match check_prefix(&reply_prefix, &cfg.magic) {
            Ok(v) => v,
            Err(e) => {
                stats.prefix_rejected.fetch_add(1, Ordering::Relaxed);
                return Err(e);
            }
        };
        let mut rest = [0u8; 32 + ml_kem_768::CT_LEN];
        s.read_exact(&mut rest).await?;
        let mut peer_x = [0u8; 32];
        peer_x.copy_from_slice(&rest[..32]);
        let mut ct_bytes = [0u8; ml_kem_768::CT_LEN];
        ct_bytes.copy_from_slice(&rest[32..]);
        let ct = ml_kem_768::CipherText::try_from_bytes(ct_bytes)
            .map_err(|_| SessionError::Crypto("ML-KEM ciphertext"))?;
        stats.kem_ops.fetch_add(1, Ordering::Relaxed);
        let ss_m = Zeroizing::new(
            dk.try_decaps(&ct)
                .map_err(|_| SessionError::Crypto("ML-KEM decapsulation"))?
                .into_bytes(),
        );
        let ss_x = x25519_shared(&eph, peer_x)?;
        let mut transcript = hello;
        transcript.extend_from_slice(&reply_prefix);
        transcript.extend_from_slice(&rest);
        let keys = derive(ss_m.as_ref(), ss_x.as_ref(), &transcript);
        Ok::<_, SessionError>((keys, peer_version.min(PROTOCOL_VERSION)))
    })
    .await;
    let (keys, version) = match res {
        Ok(r) => r?,
        Err(_) => return Err(SessionError::Timeout("handshake reply")),
    };
    stats.completed.fetch_add(1, Ordering::Relaxed);
    Ok(build(
        s,
        keys.i2r,
        keys.r2i,
        keys.id,
        version,
        cfg,
        rekey_interval,
    ))
}

/// As [`respond`] with another rekey interval (see [`initiate_with_interval`]).
pub(crate) async fn respond_with_interval(
    mut s: TcpStream,
    cfg: &HandshakeConfig,
    stats: &HandshakeStats,
    rekey_interval: u64,
) -> Result<Session, SessionError> {
    // Exactly six bytes, under the short timeout, before anything else is
    // read, before any buffer for key material exists and before any
    // cryptographic operation.
    let mut hello_prefix = [0u8; PREFIX_LEN];
    match tokio::time::timeout(cfg.prefix_timeout, s.read_exact(&mut hello_prefix)).await {
        Ok(r) => {
            r?;
        }
        Err(_) => return Err(SessionError::Timeout("handshake prefix")),
    }
    let peer_version = match check_prefix(&hello_prefix, &cfg.magic) {
        Ok(v) => v,
        Err(e) => {
            stats.prefix_rejected.fetch_add(1, Ordering::Relaxed);
            // Dropping the stream closes the connection; nothing is sent back.
            return Err(e);
        }
    };
    let res = tokio::time::timeout(cfg.handshake_timeout, async {
        let mut rest = [0u8; 32 + ml_kem_768::EK_LEN];
        s.read_exact(&mut rest).await?;
        let mut peer_x = [0u8; 32];
        peer_x.copy_from_slice(&rest[..32]);
        let mut ek_bytes = [0u8; ml_kem_768::EK_LEN];
        ek_bytes.copy_from_slice(&rest[32..]);
        let ek = ml_kem_768::EncapsKey::try_from_bytes(ek_bytes)
            .map_err(|_| SessionError::Crypto("ML-KEM encapsulation key"))?;
        stats.kem_ops.fetch_add(1, Ordering::Relaxed);
        let (ss_m, ct) = ek
            .try_encaps()
            .map_err(|_| SessionError::Crypto("ML-KEM encapsulation"))?;
        let ss_m = Zeroizing::new(ss_m.into_bytes());
        let (eph, eph_pub) = x25519_ephemeral();
        let ss_x = x25519_shared(&eph, peer_x)?;
        let mut reply = Vec::with_capacity(RESPONDER_HELLO_LEN);
        reply.extend_from_slice(&prefix(&cfg.magic));
        reply.extend_from_slice(&eph_pub);
        reply.extend_from_slice(&ct.into_bytes());
        s.write_all(&reply).await?;
        let mut transcript = Vec::with_capacity(INITIATOR_HELLO_LEN + RESPONDER_HELLO_LEN);
        transcript.extend_from_slice(&hello_prefix);
        transcript.extend_from_slice(&rest);
        transcript.extend_from_slice(&reply);
        let keys = derive(ss_m.as_ref(), ss_x.as_ref(), &transcript);
        Ok::<_, SessionError>((keys, peer_version.min(PROTOCOL_VERSION)))
    })
    .await;
    let (keys, version) = match res {
        Ok(r) => r?,
        Err(_) => return Err(SessionError::Timeout("handshake")),
    };
    stats.completed.fetch_add(1, Ordering::Relaxed);
    Ok(build(
        s,
        keys.r2i,
        keys.i2r,
        keys.id,
        version,
        cfg,
        rekey_interval,
    ))
}

/// Bounds the inbound handshakes in progress, in total and per address.
///
/// A slot is asked for when a connection is accepted, before a task is
/// spawned or a byte is read for it; a refused connection is dropped at once.
#[derive(Debug)]
pub struct HandshakeLimiter {
    max_total: usize,
    max_per_ip: usize,
    total: AtomicUsize,
    per_ip: Mutex<HashMap<IpAddr, usize>>,
}

/// A handshake slot; dropping it frees the slot.
#[derive(Debug)]
pub struct HandshakePermit {
    limiter: Arc<HandshakeLimiter>,
    ip: Option<IpAddr>,
}

impl HandshakeLimiter {
    pub fn new(max_total: usize, max_per_ip: usize) -> Arc<Self> {
        Arc::new(Self {
            max_total,
            max_per_ip,
            total: AtomicUsize::new(0),
            per_ip: Mutex::new(HashMap::new()),
        })
    }

    /// Takes a slot for a connection from `ip`. `per_ip_applies` is false for
    /// addresses exempt from the per-address limit (see
    /// [`crate::netaddr::AddrPolicy::limits_apply`]); the total always applies.
    pub fn try_acquire(
        self: &Arc<Self>,
        ip: IpAddr,
        per_ip_applies: bool,
    ) -> Option<HandshakePermit> {
        let key = crate::netaddr::ip_key(ip);
        let mut per_ip = self.per_ip.lock();
        if self.total.load(Ordering::Relaxed) >= self.max_total {
            return None;
        }
        let counted = if per_ip_applies {
            let c = per_ip.entry(key).or_insert(0);
            if *c >= self.max_per_ip {
                return None;
            }
            *c += 1;
            Some(key)
        } else {
            None
        };
        self.total.fetch_add(1, Ordering::Relaxed);
        Some(HandshakePermit {
            limiter: self.clone(),
            ip: counted,
        })
    }

    /// Handshakes in progress.
    pub fn in_progress(&self) -> usize {
        self.total.load(Ordering::Relaxed)
    }

    /// Handshakes in progress from the address unit of `ip`.
    pub fn in_progress_from(&self, ip: IpAddr) -> usize {
        self.per_ip
            .lock()
            .get(&crate::netaddr::ip_key(ip))
            .copied()
            .unwrap_or(0)
    }
}

impl Drop for HandshakePermit {
    fn drop(&mut self) {
        let mut per_ip = self.limiter.per_ip.lock();
        if let Some(ip) = self.ip
            && let Some(c) = per_ip.get_mut(&ip)
        {
            *c = c.saturating_sub(1);
            if *c == 0 {
                per_ip.remove(&ip);
            }
        }
        self.limiter.total.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    const MAGIC: [u8; 4] = *b"QBD1";

    fn cfg() -> HandshakeConfig {
        HandshakeConfig {
            magic: MAGIC,
            prefix_timeout: Duration::from_secs(2),
            handshake_timeout: Duration::from_secs(5),
            max_frame: MAX_FRAME,
        }
    }

    async fn socket_pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let (c, a) = tokio::join!(TcpStream::connect(addr), l.accept());
        (c.unwrap(), a.unwrap().0)
    }

    async fn pair(interval: u64) -> (Session, Session, Arc<HandshakeStats>, Arc<HandshakeStats>) {
        let (c, s) = socket_pair().await;
        let (si, sr) = (
            Arc::new(HandshakeStats::default()),
            Arc::new(HandshakeStats::default()),
        );
        let config = cfg();
        let (a, b) = tokio::join!(
            initiate_with_interval(c, &config, &si, interval),
            respond_with_interval(s, &config, &sr, interval)
        );
        (a.unwrap(), b.unwrap(), si, sr)
    }

    #[tokio::test]
    async fn handshake_succeeds_and_both_sides_derive_the_same_keys() {
        let (mut a, mut b, si, sr) = pair(REKEY_INTERVAL).await;
        assert_eq!(*a.send.keys.key, *b.recv.keys.key, "initiator to responder");
        assert_eq!(*a.recv.keys.key, *b.send.keys.key, "responder to initiator");
        assert_ne!(*a.send.keys.key, *a.recv.keys.key, "directions differ");
        assert_ne!(*a.send.keys.key, [0u8; 32]);
        assert_eq!(a.id, b.id);
        assert_eq!(a.version, PROTOCOL_VERSION);
        assert_eq!(b.version, PROTOCOL_VERSION);
        // Keygen and decapsulation on one side, encapsulation on the other.
        assert_eq!(si.kem_ops.load(Ordering::Relaxed), 2);
        assert_eq!(sr.kem_ops.load(Ordering::Relaxed), 1);
        assert_eq!(si.completed.load(Ordering::Relaxed), 1);
        assert_eq!(sr.completed.load(Ordering::Relaxed), 1);

        a.send.send(b"from the initiator").await.unwrap();
        assert_eq!(b.recv.recv().await.unwrap(), b"from the initiator");
        b.send.send(b"").await.unwrap();
        assert_eq!(b.send.keys.counter, 1);
        assert_eq!(a.recv.recv().await.unwrap(), b"");
        let big = vec![0xa5u8; 300_000];
        b.send.send(&big).await.unwrap();
        assert_eq!(a.recv.recv().await.unwrap(), big);

        // Two sessions never share keys.
        let (c, _d, _, _) = pair(REKEY_INTERVAL).await;
        assert_ne!(*c.send.keys.key, *a.send.keys.key);
        assert_ne!(c.id, a.id);
    }

    /// Sends exactly `prefix` to a responder and returns what the responder
    /// made of it, its counters, and whether the client saw the connection
    /// close without having sent anything else.
    async fn six_bytes_only(prefix: [u8; 6]) -> (SessionError, Arc<HandshakeStats>, bool) {
        let (mut c, s) = socket_pair().await;
        let stats = Arc::new(HandshakeStats::default());
        let st = stats.clone();
        // A long handshake timeout: if the responder waited for the rest of
        // the hello it would sit here for a minute and the test would fail on
        // the two-second bound below.
        let config = HandshakeConfig {
            handshake_timeout: Duration::from_secs(60),
            prefix_timeout: Duration::from_secs(60),
            ..cfg()
        };
        let server = tokio::spawn(async move { respond(s, &config, &st).await });
        c.write_all(&prefix).await.unwrap();
        let res = tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .expect("the responder decided after six bytes")
            .unwrap();
        let err = match res {
            Ok(_) => panic!("handshake must fail"),
            Err(e) => e,
        };
        // The client sent six bytes and nothing more; the responder closed.
        let mut buf = [0u8; 64];
        let closed = matches!(
            tokio::time::timeout(Duration::from_secs(2), c.read(&mut buf)).await,
            Ok(Ok(0)) | Ok(Err(_))
        );
        (err, stats, closed)
    }

    #[tokio::test]
    async fn wrong_magic_is_rejected_after_exactly_six_bytes_and_before_any_kem_operation() {
        let mut p = prefix(&MAGIC);
        p[..4].copy_from_slice(b"QBQ1");
        let (err, stats, closed) = six_bytes_only(p).await;
        assert!(matches!(err, SessionError::WrongNetwork), "{err}");
        assert_eq!(stats.kem_ops.load(Ordering::Relaxed), 0, "no KEM work");
        assert_eq!(stats.prefix_rejected.load(Ordering::Relaxed), 1);
        assert_eq!(stats.completed.load(Ordering::Relaxed), 0);
        assert!(closed, "connection closed, nothing sent back");
    }

    #[tokio::test]
    async fn unsupported_versions_are_rejected_after_exactly_six_bytes_and_before_any_kem_operation()
     {
        for version in [0u16, 1, PROTOCOL_VERSION + 1, u16::MAX] {
            let mut p = prefix(&MAGIC);
            p[4..].copy_from_slice(&version.to_le_bytes());
            let (err, stats, closed) = six_bytes_only(p).await;
            assert!(
                matches!(err, SessionError::UnsupportedVersion(v) if v == version),
                "{err}"
            );
            assert_eq!(stats.kem_ops.load(Ordering::Relaxed), 0, "no KEM work");
            assert_eq!(stats.prefix_rejected.load(Ordering::Relaxed), 1);
            assert!(closed);
        }
        // The magic is compared first: both wrong reports the network.
        let (err, _, _) = six_bytes_only(*b"XXXX\xff\xff").await;
        assert!(matches!(err, SessionError::WrongNetwork));
    }

    #[tokio::test]
    async fn the_initiator_checks_the_reply_prefix_before_decapsulating() {
        for (reply, wrong_network) in [(*b"QBQ1\x02\x00", true), (*b"QBD1\x09\x00", false)] {
            let (c, mut s) = socket_pair().await;
            let stats = HandshakeStats::default();
            let server = tokio::spawn(async move {
                let mut hello = vec![0u8; INITIATOR_HELLO_LEN];
                s.read_exact(&mut hello).await.unwrap();
                // Six bytes only: the initiator must decide on them alone.
                s.write_all(&reply).await.unwrap();
                tokio::time::sleep(Duration::from_secs(3)).await;
                drop(s);
            });
            let config = HandshakeConfig {
                handshake_timeout: Duration::from_secs(60),
                ..cfg()
            };
            let err =
                match tokio::time::timeout(Duration::from_secs(2), initiate(c, &config, &stats))
                    .await
                    .expect("decided on six bytes")
                {
                    Ok(_) => panic!("handshake must fail"),
                    Err(e) => e,
                };
            if wrong_network {
                assert!(matches!(err, SessionError::WrongNetwork), "{err}");
            } else {
                assert!(matches!(err, SessionError::UnsupportedVersion(9)), "{err}");
            }
            // Key generation only: no decapsulation happened.
            assert_eq!(stats.kem_ops.load(Ordering::Relaxed), 1);
            assert_eq!(stats.prefix_rejected.load(Ordering::Relaxed), 1);
            server.abort();
        }
    }

    #[tokio::test]
    async fn a_silent_connection_times_out_at_the_prefix() {
        let (_c, s) = socket_pair().await;
        let stats = HandshakeStats::default();
        let config = HandshakeConfig {
            prefix_timeout: Duration::from_millis(150),
            ..cfg()
        };
        let started = std::time::Instant::now();
        let err = respond(s, &config, &stats).await.err().unwrap();
        assert!(matches!(err, SessionError::Timeout("handshake prefix")));
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(stats.kem_ops.load(Ordering::Relaxed), 0);

        // A valid prefix and then silence: the handshake timeout applies.
        let (mut c, s) = socket_pair().await;
        c.write_all(&prefix(&MAGIC)).await.unwrap();
        let config = HandshakeConfig {
            handshake_timeout: Duration::from_millis(150),
            ..cfg()
        };
        let err = respond(s, &config, &stats).await.err().unwrap();
        assert!(matches!(err, SessionError::Timeout("handshake")));
        assert_eq!(stats.kem_ops.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn a_malformed_encapsulation_key_fails_without_a_panic() {
        let (mut c, s) = socket_pair().await;
        let stats = HandshakeStats::default();
        let mut hello = prefix(&MAGIC).to_vec();
        hello.extend_from_slice(&[0xffu8; 32 + ml_kem_768::EK_LEN]);
        c.write_all(&hello).await.unwrap();
        let err = respond(s, &cfg(), &stats).await.err().unwrap();
        assert!(matches!(err, SessionError::Crypto(_)), "{err}");
    }

    #[tokio::test]
    async fn rekeying_happens_at_the_interval_on_both_ends() {
        const INTERVAL: u64 = 8;
        let (mut a, mut b, _, _) = pair(INTERVAL).await;
        let first = *a.send.keys.key;
        let second = tagged(tags::REKEY, &first);
        let third = tagged(tags::REKEY, &second);
        for i in 0u64..20 {
            let epoch = i / INTERVAL;
            assert_eq!(a.send.epoch(), epoch, "frame {i}");
            assert_eq!(b.recv.epoch(), epoch, "frame {i}");
            assert_eq!(a.send.keys.counter, i % INTERVAL);
            assert_eq!(b.recv.keys.counter, i % INTERVAL);
            let expected = [first, second, third][epoch as usize];
            assert_eq!(*a.send.keys.key, expected, "frame {i}");
            assert_eq!(*b.recv.keys.key, expected, "frame {i}");
            let msg = i.to_le_bytes();
            a.send.send(&msg).await.unwrap();
            assert_eq!(b.recv.recv().await.unwrap(), msg);
        }
        assert_eq!(a.send.epoch(), 2);
        // The other direction is independent: it has not sent a frame.
        assert_eq!(b.send.epoch(), 0);
        assert_eq!(a.recv.epoch(), 0);
        for i in 0u64..9 {
            b.send.send(&[i as u8]).await.unwrap();
            assert_eq!(a.recv.recv().await.unwrap(), [i as u8]);
        }
        assert_eq!(b.send.epoch(), 1);
        assert_eq!(a.recv.epoch(), 1);
        assert_eq!(a.send.epoch(), 2);
    }

    #[test]
    fn the_real_interval_rekeys_exactly_at_two_to_the_twenty_frames() {
        assert_eq!(REKEY_INTERVAL, 1 << 20);
        let start = [0x42u8; 32];
        let mut send = FrameKey::new(Zeroizing::new(start), REKEY_INTERVAL);
        let mut recv = FrameKey::new(Zeroizing::new(start), REKEY_INTERVAL);
        // The last frames under the first key, sealed and opened for real.
        send.counter = REKEY_INTERVAL - 3;
        recv.counter = REKEY_INTERVAL - 3;
        for i in 0u64..6 {
            let before = (send.epoch, send.counter);
            let frame = send.seal(&i.to_le_bytes()).unwrap();
            let len: [u8; 4] = frame[..4].try_into().unwrap();
            assert_eq!(
                recv.open(&len, frame[4..].to_vec()).unwrap(),
                i.to_le_bytes()
            );
            let expected = if i < 3 {
                (0, REKEY_INTERVAL - 3 + i)
            } else {
                (1, i - 3)
            };
            assert_eq!(before, expected, "frame {i}");
            assert_eq!((recv.epoch, recv.counter), (send.epoch, send.counter));
        }
        assert_eq!(*send.key, tagged(tags::REKEY, &start));
        assert_eq!(*recv.key, *send.key);

        // Counting a full interval frame by frame gives the same result, and
        // the counter is always below the interval.
        let mut k = FrameKey::new(Zeroizing::new(start), REKEY_INTERVAL);
        for _ in 0..REKEY_INTERVAL - 1 {
            k.advance().unwrap();
        }
        assert_eq!((k.epoch, k.counter), (0, REKEY_INTERVAL - 1));
        assert_eq!(*k.key, start);
        k.advance().unwrap();
        assert_eq!((k.epoch, k.counter), (1, 0));
        assert_eq!(*k.key, tagged(tags::REKEY, &start));
    }

    #[test]
    fn a_counter_can_never_wrap() {
        let mut k = FrameKey::new(Zeroizing::new([1u8; 32]), u64::MAX);
        k.counter = u64::MAX;
        assert!(matches!(k.advance(), Err(SessionError::CounterExhausted)));
        let mut k = FrameKey::new(Zeroizing::new([1u8; 32]), 4);
        k.epoch = u64::MAX;
        k.counter = 3;
        assert!(matches!(k.advance(), Err(SessionError::CounterExhausted)));
        // An interval of zero is treated as one: every frame rekeys.
        let mut k = FrameKey::new(Zeroizing::new([1u8; 32]), 0);
        k.advance().unwrap();
        assert_eq!((k.epoch, k.counter), (1, 0));
    }

    #[tokio::test]
    async fn a_tampered_frame_closes_the_session() {
        for flip in ["ciphertext", "tag", "length"] {
            let (mut a, mut b, _, _) = pair(REKEY_INTERVAL).await;
            a.send.send(b"intact").await.unwrap();
            assert_eq!(b.recv.recv().await.unwrap(), b"intact");
            let mut frame = a.send.keys.seal(b"a message of some length").unwrap();
            match flip {
                "ciphertext" => frame[6] ^= 0x01,
                "tag" => {
                    let last = frame.len() - 1;
                    frame[last] ^= 0x80;
                }
                _ => {
                    // One byte shorter: the bytes that follow are still there,
                    // but the authenticated length no longer matches.
                    let n = u32::from_le_bytes(frame[..4].try_into().unwrap()) - 1;
                    frame[..4].copy_from_slice(&n.to_le_bytes());
                }
            }
            a.send.w.write_all(&frame).await.unwrap();
            let err = b.recv.recv().await.err().unwrap();
            assert!(matches!(err, SessionError::Auth), "{flip}: {err}");
            // The session is unusable afterwards, even for intact frames.
            a.send.send(b"later").await.unwrap();
            assert!(matches!(b.recv.recv().await, Err(SessionError::Closed)));
        }
    }

    #[tokio::test]
    async fn an_oversized_frame_is_rejected_before_allocation() {
        let (mut a, mut b, _, _) = pair(REKEY_INTERVAL).await;
        // Only the length prefix is sent. A receiver that allocated or waited
        // for the body would hang here; it must fail on the four bytes alone.
        let claimed = (MAX_FRAME + TAG_LEN + 1) as u32;
        a.send.w.write_all(&claimed.to_le_bytes()).await.unwrap();
        let err = tokio::time::timeout(Duration::from_secs(2), b.recv.recv())
            .await
            .expect("decided on the length alone")
            .err()
            .unwrap();
        assert!(
            matches!(err, SessionError::FrameTooLarge { len, max } if len == MAX_FRAME + 1 && max == MAX_FRAME),
            "{err}"
        );
        assert!(matches!(b.recv.recv().await, Err(SessionError::Closed)));

        // The largest length a u32 can carry.
        let (mut a, mut b, _, _) = pair(REKEY_INTERVAL).await;
        a.send.w.write_all(&u32::MAX.to_le_bytes()).await.unwrap();
        let err = tokio::time::timeout(Duration::from_secs(2), b.recv.recv())
            .await
            .unwrap()
            .err()
            .unwrap();
        assert!(matches!(err, SessionError::FrameTooLarge { .. }));

        // A lowered limit applies the same way, and to the sender as well.
        let (mut a, mut b, _, _) = pair(REKEY_INTERVAL).await;
        b.recv.set_max_frame(100);
        a.send.send(&[0u8; 101]).await.unwrap();
        assert!(matches!(
            b.recv.recv().await,
            Err(SessionError::FrameTooLarge { len: 101, max: 100 })
        ));
        a.send.max_frame = 10;
        assert!(matches!(
            a.send.send(&[0u8; 11]).await,
            Err(SessionError::FrameTooLarge { len: 11, max: 10 })
        ));

        // A frame too short to hold its tag.
        let (mut a, mut b, _, _) = pair(REKEY_INTERVAL).await;
        a.send.w.write_all(&15u32.to_le_bytes()).await.unwrap();
        assert!(matches!(
            b.recv.recv().await,
            Err(SessionError::FrameTooSmall)
        ));
    }

    #[tokio::test]
    async fn a_frame_at_the_limit_is_accepted() {
        let (mut a, mut b, _, _) = pair(REKEY_INTERVAL).await;
        b.recv.set_max_frame(4096);
        let payload = vec![7u8; 4096];
        let (sent, got) = tokio::join!(a.send.send(&payload), b.recv.recv());
        sent.unwrap();
        assert_eq!(got.unwrap(), payload);
    }

    #[test]
    fn handshake_slots_are_bounded_in_total_and_per_address() {
        let l = HandshakeLimiter::new(4, 2);
        let a: IpAddr = "5.6.7.8".parse().unwrap();
        let b: IpAddr = "9.9.9.9".parse().unwrap();
        let p1 = l.try_acquire(a, true).unwrap();
        let p2 = l.try_acquire(a, true).unwrap();
        assert!(l.try_acquire(a, true).is_none(), "third from one address");
        assert_eq!(l.in_progress_from(a), 2);
        let p3 = l.try_acquire(b, true).unwrap();
        let p4 = l.try_acquire(b, true).unwrap();
        assert_eq!(l.in_progress(), 4);
        let c: IpAddr = "1.1.1.1".parse().unwrap();
        assert!(l.try_acquire(c, true).is_none(), "total reached");
        assert!(l.try_acquire(c, false).is_none(), "total always applies");
        drop(p1);
        assert_eq!(l.in_progress(), 3);
        assert_eq!(l.in_progress_from(a), 1);
        let p5 = l.try_acquire(a, true).unwrap();
        drop((p2, p3, p4, p5));
        assert_eq!(l.in_progress(), 0);
        assert_eq!(l.in_progress_from(a), 0);
        assert_eq!(l.in_progress_from(b), 0);
        // Exempt addresses are bounded by the total only.
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let held: Vec<_> = (0..4).map(|_| l.try_acquire(lo, false).unwrap()).collect();
        assert!(l.try_acquire(lo, false).is_none());
        drop(held);
        // An IPv6 /64 is one address unit.
        let v6a: IpAddr = "2a01:4f8:1:2::1".parse().unwrap();
        let v6b: IpAddr = "2a01:4f8:1:2::2".parse().unwrap();
        let _x = l.try_acquire(v6a, true).unwrap();
        let _y = l.try_acquire(v6b, true).unwrap();
        assert!(l.try_acquire(v6a, true).is_none());
    }
}
