//! Signed messages for login and proof of ownership ("Sign in with
//! QUBIQOIN"), specified in `docs/spec/wallet-keys.md`.
//!
//! A service shows a message that binds its own domain, the network, the
//! user's address, a nonce it chose, the time of issue, an expiry and a
//! statement. The wallet signs the message with the key of the address,
//! with both components of PQ-DUAL-v1.
//!
//! **Why this can never be a spend.** A transaction authorization signs
//! the 32 bytes `A = HP("Qubiqoin/auth/v1", M, key_id)`. A signed message
//! signs the 32 bytes `HP("Qubiqoin/signed-message/v1", ...)`. `HP` starts
//! its input with the length of the tag and the tag, so the two inputs
//! differ in their first bytes for every possible content, and the same
//! 32 bytes would need a collision of SHA3-256. A signature made for one
//! is therefore not a signature for the other, although both use the same
//! key and the same signature context strings.
//!
//! Only single-owner addresses can sign messages in this version.

use crate::domains;
use crate::error::{Result, WalletError};
use crate::state::Owner;
use crate::transfer::{base64_decode, base64_encode};
use crate::wallet::Wallet;
use qubiqoin_core::address::Address;
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::policy::Policy;
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::tagged_parts;
use qubiqoin_crypto::pqdual::{self, KEY_BUNDLE_LEN, KeyBundle, ML_SIG_LEN, SLH_SIG_LEN};

/// Magic of a signed message.
pub const MESSAGE_MAGIC: &[u8; 4] = b"qbqm";
pub const MESSAGE_VERSION: u8 = 1;
pub const MAX_DOMAIN_LEN: usize = 253;
pub const MIN_NONCE_LEN: usize = 8;
pub const MAX_NONCE_LEN: usize = 64;
pub const MAX_STATEMENT_LEN: usize = 512;
/// Seconds a message may claim to be issued in the future (clock skew).
pub const MAX_CLOCK_SKEW: u64 = 300;

fn err<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::Message(m.into()))
}

/// What is signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginMessage {
    /// The domain of the service that asks, for example `example.com`.
    pub domain: String,
    pub network: Network,
    /// The commitment of the address that signs.
    pub address: Hash32,
    /// Chosen by the service, used once.
    pub nonce: String,
    /// Unix seconds.
    pub issued_at: u64,
    /// Unix seconds; the signature is not accepted afterwards.
    pub expires_at: u64,
    /// What the user agrees to, in one line.
    pub statement: String,
}

impl LoginMessage {
    /// Checks the bounds of every field: the domain is 1 to 253 characters
    /// of `a-z`, `0-9`, `.`, `-` and `:`; the nonce is 8 to 64 ASCII
    /// letters and digits; the statement is at most 512 bytes without
    /// control characters; the expiry is after the time of issue.
    pub fn validate(&self) -> Result<()> {
        let d = self.domain.as_bytes();
        if d.is_empty()
            || d.len() > MAX_DOMAIN_LEN
            || !d
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-:".contains(b))
        {
            return err("malformed domain");
        }
        let n = self.nonce.as_bytes();
        if !(MIN_NONCE_LEN..=MAX_NONCE_LEN).contains(&n.len())
            || !n.iter().all(u8::is_ascii_alphanumeric)
        {
            return err("the nonce must be 8 to 64 letters and digits");
        }
        if self.statement.len() > MAX_STATEMENT_LEN || self.statement.chars().any(char::is_control)
        {
            return err("malformed statement");
        }
        if self.expires_at <= self.issued_at {
            return err("the message expires before it is issued");
        }
        Ok(())
    }

    /// The 32 bytes both signature components sign:
    ///
    /// ```text
    /// HP("Qubiqoin/signed-message/v1",
    ///    DOMAIN(network), domain, u8(network id), address, nonce,
    ///    u64(issued_at), u64(expires_at), statement, key_id)
    /// ```
    pub fn digest(&self, key_id: &Hash32) -> Hash32 {
        tagged_parts(
            domains::SIGNED_MESSAGE,
            &[
                &self.network.params().domain(),
                self.domain.as_bytes(),
                &[self.network.id()],
                &self.address,
                self.nonce.as_bytes(),
                &self.issued_at.to_le_bytes(),
                &self.expires_at.to_le_bytes(),
                self.statement.as_bytes(),
                key_id,
            ],
        )
    }

    /// The text a wallet shows the user before signing.
    pub fn display_text(&self) -> String {
        format!(
            "{} wants you to sign in with your QUBIQOIN address:\n{}\n\n{}\n\nNetwork: {}\nNonce: {}\nIssued At: {}\nExpiration Time: {}",
            self.domain,
            Address::new(self.network, self.address).encode(),
            self.statement,
            self.network.as_str(),
            self.nonce,
            self.issued_at,
            self.expires_at
        )
    }
}

/// A message with the key bundle of its address and both signatures.
#[derive(Clone, PartialEq, Eq)]
pub struct SignedLogin {
    pub message: LoginMessage,
    pub key_bundle: Box<[u8; KEY_BUNDLE_LEN]>,
    pub ml_sig: Box<[u8; ML_SIG_LEN]>,
    pub slh_sig: Box<[u8; SLH_SIG_LEN]>,
}

impl core::fmt::Debug for SignedLogin {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SignedLogin")
            .field("message", &self.message)
            .finish_non_exhaustive()
    }
}

impl SignedLogin {
    pub fn to_bytes(&self) -> Vec<u8> {
        let m = &self.message;
        let mut w = Writer::with_capacity(KEY_BUNDLE_LEN + ML_SIG_LEN + SLH_SIG_LEN + 256);
        w.raw(MESSAGE_MAGIC)
            .u8(MESSAGE_VERSION)
            .u8(m.network.id())
            .raw(&m.address)
            .u64(m.issued_at)
            .u64(m.expires_at)
            .u8(m.domain.len() as u8)
            .raw(m.domain.as_bytes())
            .u8(m.nonce.len() as u8)
            .raw(m.nonce.as_bytes())
            .u16(m.statement.len() as u16)
            .raw(m.statement.as_bytes())
            .raw(self.key_bundle.as_ref())
            .raw(self.ml_sig.as_ref())
            .raw(self.slh_sig.as_ref());
        w.0
    }

    /// Strict decoding; the message fields must pass
    /// [`LoginMessage::validate`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let bad = |_| WalletError::Message("truncated".into());
        let text = |b: &[u8]| {
            String::from_utf8(b.to_vec()).map_err(|_| WalletError::Message("malformed text".into()))
        };
        let mut r = Reader::new(bytes);
        if r.take(4).map_err(bad)? != MESSAGE_MAGIC {
            return err("not a signed message");
        }
        if r.u8().map_err(bad)? != MESSAGE_VERSION {
            return err("unsupported version");
        }
        let Some(network) = Network::from_id(r.u8().map_err(bad)?) else {
            return err("unknown network");
        };
        let address: Hash32 = r.array().map_err(bad)?;
        let issued_at = r.u64().map_err(bad)?;
        let expires_at = r.u64().map_err(bad)?;
        let n = r.u8().map_err(bad)? as usize;
        let domain = text(r.take(n).map_err(bad)?)?;
        let n = r.u8().map_err(bad)? as usize;
        let nonce = text(r.take(n).map_err(bad)?)?;
        let n = r.u16().map_err(bad)? as usize;
        if n > MAX_STATEMENT_LEN {
            return err("malformed statement");
        }
        let statement = text(r.take(n).map_err(bad)?)?;
        let signed = Self {
            message: LoginMessage {
                domain,
                network,
                address,
                nonce,
                issued_at,
                expires_at,
                statement,
            },
            key_bundle: r.boxed().map_err(bad)?,
            ml_sig: r.boxed().map_err(bad)?,
            slh_sig: r.boxed().map_err(bad)?,
        };
        if r.finish().is_err() {
            return err("trailing bytes");
        }
        signed.message.validate()?;
        Ok(signed)
    }

    pub fn to_base64(&self) -> String {
        base64_encode(&self.to_bytes())
    }

    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes = base64_decode(text.trim()).map_err(|m| WalletError::Message(m.into()))?;
        Self::from_bytes(&bytes)
    }
}

/// What a verifier expects of a signed message.
#[derive(Clone, Copy, Debug)]
pub struct LoginExpectation<'a> {
    /// The verifier's own domain.
    pub domain: &'a str,
    pub network: Network,
    /// The nonce the verifier issued for this login.
    pub nonce: &'a str,
    /// The verifier's clock, Unix seconds.
    pub now: u64,
}

/// Verifies a signed message and returns the commitment of the address
/// that signed it. Fails when the message is for another domain, network
/// or nonce, is expired or not yet valid, when the key is not the owner of
/// the address, or when either signature component does not verify.
pub fn verify_login(signed: &SignedLogin, expect: &LoginExpectation) -> Result<Hash32> {
    let m = &signed.message;
    m.validate()?;
    if m.domain != expect.domain {
        return err("the message was signed for another domain");
    }
    if m.network != expect.network {
        return err("the message was signed for another network");
    }
    if m.nonce != expect.nonce {
        return err("the message carries another nonce");
    }
    if expect.now > m.expires_at {
        return err("the message has expired");
    }
    if m.issued_at > expect.now.saturating_add(MAX_CLOCK_SKEW) {
        return err("the message is not valid yet");
    }
    let Ok(bundle) = KeyBundle::from_bytes(signed.key_bundle.as_ref()) else {
        return err("malformed key bundle");
    };
    let key_id = bundle.key_id();
    let owner = Policy::single(key_id)?.commitment();
    if owner != m.address {
        return err("the key is not the owner of the address");
    }
    let digest = m.digest(&key_id);
    if !pqdual::verify_auth(&bundle, &digest, &signed.ml_sig[..], &signed.slh_sig[..]) {
        return err("the signature does not verify");
    }
    Ok(m.address)
}

impl Wallet {
    /// Signs `message` with the key of its address, which must be the
    /// single-owner address of one of this wallet's keys on this wallet's
    /// network. Takes about two seconds.
    ///
    /// Show [`LoginMessage::display_text`] to the user first: the domain
    /// in it is the service that will be logged in to.
    pub fn sign_login(&self, message: &LoginMessage) -> Result<SignedLogin> {
        message.validate()?;
        if message.network != self.network() {
            return err("the message is for another network");
        }
        let Some(Owner::Key(path)) = self.owner_of(&message.address) else {
            return err("the address is not a single-owner address of this wallet");
        };
        let secret = self.master()?.secret_bundle(self.network(), &path);
        let bundle = secret.public();
        let digest = message.digest(&bundle.key_id());
        let signatures = secret
            .sign_auth(&digest)
            .map_err(|_| WalletError::Randomness)?;
        Ok(SignedLogin {
            message: message.clone(),
            key_bundle: Box::new(bundle.to_bytes()),
            ml_sig: signatures.ml_sig,
            slh_sig: signatures.slh_sig,
        })
    }

    /// The address of the wallet's identity key (the first key of the
    /// identity chain), for logins that should not reveal a payment
    /// address.
    pub fn identity_address(&mut self) -> Result<Address> {
        let path = crate::keys::KeyPath::new(self.state.account, crate::keys::Purpose::Identity, 0);
        let key = self.key_at(path)?;
        self.mark_issued(&path);
        Ok(Address::new(self.network(), key.commitment))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> LoginMessage {
        LoginMessage {
            domain: "example.com".into(),
            network: Network::Devnet,
            address: [7; 32],
            nonce: "a1B2c3D4e5".into(),
            issued_at: 1_800_000_000,
            expires_at: 1_800_000_600,
            statement: "Sign in to Example. This does not move any coins.".into(),
        }
    }

    #[test]
    fn field_bounds() {
        message().validate().unwrap();
        let bad = |f: &dyn Fn(&mut LoginMessage)| {
            let mut m = message();
            f(&mut m);
            m.validate().is_err()
        };
        assert!(bad(&|m| m.domain = String::new()));
        assert!(bad(&|m| m.domain = "Example.com".into()));
        assert!(bad(&|m| m.domain = "exa mple.com".into()));
        assert!(bad(&|m| m.domain = "ex\u{e4}mple.com".into()));
        assert!(bad(&|m| m.domain = "a".repeat(254)));
        assert!(!bad(&|m| m.domain = "localhost:8080".into()));
        assert!(bad(&|m| m.nonce = "short".into()));
        assert!(bad(&|m| m.nonce = "x".repeat(65)));
        assert!(bad(&|m| m.nonce = "has space 12".into()));
        assert!(bad(&|m| m.statement = "line\nbreak".into()));
        assert!(bad(&|m| m.statement = "x".repeat(513)));
        assert!(!bad(&|m| m.statement = String::new()));
        assert!(bad(&|m| m.expires_at = m.issued_at));
        assert!(bad(&|m| m.expires_at = m.issued_at - 1));
    }

    #[test]
    fn the_digest_binds_every_field_and_is_not_an_authorization_message() {
        let m = message();
        let key_id = [9u8; 32];
        let d = m.digest(&key_id);
        // The documented construction.
        let want = tagged_parts(
            "Qubiqoin/signed-message/v1",
            &[
                &Network::Devnet.params().domain(),
                b"example.com",
                &[3],
                &[7; 32],
                b"a1B2c3D4e5",
                &1_800_000_000u64.to_le_bytes(),
                &1_800_000_600u64.to_le_bytes(),
                m.statement.as_bytes(),
                &key_id,
            ],
        );
        assert_eq!(d, want);
        let changed: Vec<LoginMessage> = vec![
            LoginMessage {
                domain: "example.org".into(),
                ..m.clone()
            },
            LoginMessage {
                network: Network::Testnet,
                ..m.clone()
            },
            LoginMessage {
                address: [8; 32],
                ..m.clone()
            },
            LoginMessage {
                nonce: "a1B2c3D4e6".into(),
                ..m.clone()
            },
            LoginMessage {
                issued_at: m.issued_at + 1,
                ..m.clone()
            },
            LoginMessage {
                expires_at: m.expires_at + 1,
                ..m.clone()
            },
            LoginMessage {
                statement: "Sign in to Example.".into(),
                ..m.clone()
            },
        ];
        for c in &changed {
            assert_ne!(c.digest(&key_id), d);
        }
        assert_ne!(m.digest(&[10; 32]), d);
        // Moving bytes between neighbouring text fields changes the digest
        // (every part is length-prefixed).
        let shifted = LoginMessage {
            domain: "example.coma".into(),
            nonce: "1B2c3D4e5".into(),
            ..m.clone()
        };
        assert_ne!(shifted.digest(&key_id), d);
        // The same bytes under the authorization tag are another message:
        // `A = HP("Qubiqoin/auth/v1", M, key_id)`.
        for candidate_m in [d, [0u8; 32], key_id] {
            assert_ne!(
                qubiqoin_core::sighash::auth_message(&candidate_m, &key_id),
                d
            );
        }
        assert_ne!(domains::SIGNED_MESSAGE, qubiqoin_crypto::domains::AUTH);
        let text = m.display_text();
        assert!(text.starts_with("example.com wants you to sign in with your QUBIQOIN address:\n"));
        assert!(text.contains(&Address::new(Network::Devnet, [7; 32]).encode()));
        assert!(text.contains("Nonce: a1B2c3D4e5"));
        assert!(text.contains("Network: devnet"));
    }

    fn unsigned() -> SignedLogin {
        SignedLogin {
            message: message(),
            key_bundle: {
                let mut b = Box::new([5u8; KEY_BUNDLE_LEN]);
                b[0] = 1;
                b
            },
            ml_sig: Box::new([1; ML_SIG_LEN]),
            slh_sig: Box::new([2; SLH_SIG_LEN]),
        }
    }

    #[test]
    fn encoding_is_strict() {
        let s = unsigned();
        let bytes = s.to_bytes();
        assert_eq!(SignedLogin::from_bytes(&bytes).unwrap(), s);
        assert_eq!(SignedLogin::from_base64(&s.to_base64()).unwrap(), s);
        let mut long = bytes.clone();
        long.push(0);
        assert!(SignedLogin::from_bytes(&long).is_err());
        for cut in [0, 3, 5, 40, 60, 100, bytes.len() - 1] {
            assert!(SignedLogin::from_bytes(&bytes[..cut]).is_err());
        }
        let mut b = bytes.clone();
        b[4] = 2;
        assert!(SignedLogin::from_bytes(&b).is_err());
        let mut b = bytes.clone();
        b[5] = 9;
        assert!(SignedLogin::from_bytes(&b).is_err());
        // A decoded message with invalid fields is refused.
        let mut invalid = unsigned();
        invalid.message.nonce = "bad nonce!".into();
        assert!(SignedLogin::from_bytes(&invalid.to_bytes()).is_err());
        // Debug shows the message, not the signatures.
        let rendered = format!("{s:?}");
        assert!(rendered.contains("example.com"));
        assert!(rendered.len() < 1000);
    }

    #[test]
    fn verification_checks_expectations_before_signatures() {
        let s = unsigned();
        let expect = LoginExpectation {
            domain: "example.com",
            network: Network::Devnet,
            nonce: "a1B2c3D4e5",
            now: 1_800_000_100,
        };
        let failure = |s: &SignedLogin, e: &LoginExpectation| match verify_login(s, e) {
            Err(WalletError::Message(m)) => m,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(
            failure(
                &s,
                &LoginExpectation {
                    domain: "evil.com",
                    ..expect
                }
            )
            .contains("another domain")
        );
        assert!(
            failure(
                &s,
                &LoginExpectation {
                    network: Network::Testnet,
                    ..expect
                }
            )
            .contains("another network")
        );
        assert!(
            failure(
                &s,
                &LoginExpectation {
                    nonce: "a1B2c3D4e6",
                    ..expect
                }
            )
            .contains("another nonce")
        );
        assert!(
            failure(
                &s,
                &LoginExpectation {
                    now: 1_800_000_601,
                    ..expect
                }
            )
            .contains("expired")
        );
        assert!(
            failure(
                &s,
                &LoginExpectation {
                    now: 1_799_999_699,
                    ..expect
                }
            )
            .contains("not valid yet")
        );
        // With matching expectations this fake fails on the key, and with
        // the right address on the signature.
        assert!(failure(&s, &expect).contains("not the owner"));
        let mut right_address = unsigned();
        let key_id = KeyBundle::from_bytes(right_address.key_bundle.as_ref())
            .unwrap()
            .key_id();
        right_address.message.address = Policy::single(key_id).unwrap().commitment();
        assert!(failure(&right_address, &expect).contains("does not verify"));
    }
}
