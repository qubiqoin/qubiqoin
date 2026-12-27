//! An off-chain request and its signatures. No wallet key path, transaction,
//! spend permission, account number, password or address is on this wire.
//! The request id covers the maker and every economic term. Match and
//! cancellation actions cover that exact id and repeat its terms.
use crate::RecoveryPhrase;
use qubiqoin_core::Network;
use qubiqoin_crypto::{
    hash::{shake, tagged_parts},
    pqdual::{KeyBundle, SEED_LEN, SecretBundle, verify_auth},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Maximum signed publication interval, independent of relay retention and
/// settlement. Matches and cancellations must repeat the original expiry.
pub const LIFETIME: u64 = 30 * 86_400;
pub const SKEW: u64 = 90;
pub const PRESENCE_TTL: u64 = 90;
const MAX: u64 = 2_100_000_000_000_000;
const INVALID: &str = "Invalid QBQ/BTC market request.";
const AUTH: &str = "Invalid market signature.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub kind: String,
    pub id: String,
    pub side: String,
    pub qbq_qubits: u64,
    pub btc_sats: u64,
    pub created: u64,
    pub expires: u64,
    pub nonce: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub action: Action,
    pub key: String,
    pub ml: String,
    pub slh: String,
}

/// Volatile maker availability. This is a separate message, never a request,
/// proof, match, cancellation or journal entry.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presence {
    pub presence: u64,
    key: String,
    ml: String,
    slh: String,
}

fn key(phrase: &RecoveryPhrase) -> SecretBundle {
    let root = phrase.master_seed("").derive_secret(
        "QUBIQOIN/MARKET/v1/key",
        &Network::Mainnet.params().genesis_hash(),
    );
    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    shake("QUBIQOIN/MARKET/v1/dual", &root[..], &mut seed[..]);
    SecretBundle::from_seed(&seed)
}

pub fn identity(phrase: &RecoveryPhrase) -> String {
    hex::encode(key(phrase).public().key_id())
}

pub fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.as_bytes()
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

impl Action {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.side.as_str(), "buy" | "sell")
            || !is_hex(&self.nonce, 32)
            || self.nonce.bytes().all(|b| b == b'0')
            || !(100_000..=MAX).contains(&self.qbq_qubits)
            || !(2_000..=MAX).contains(&self.btc_sats)
            || !(500_000_000..=4_102_444_800).contains(&self.created)
            || self.expires <= self.created
            || self.expires - self.created > LIFETIME + SKEW
        {
            return Err(INVALID);
        }
        match self.kind.as_str() {
            "publish"
                if self.id.is_empty()
                    && (600..=LIFETIME).contains(&(self.expires - self.created)) =>
            {
                Ok(())
            }
            "match" | "cancel" if is_hex(&self.id, 64) => Ok(()),
            _ => Err(INVALID),
        }
    }
    pub fn fresh(&self, now: u64) -> Result<(), &'static str> {
        self.validate()?;
        if self.created.abs_diff(now) > SKEW || self.expires <= now {
            return Err("The request expired or the clock differs by more than 90 seconds.");
        }
        Ok(())
    }
    pub fn follows(&self, publication: &Signed) -> bool {
        let a = &publication.action;
        a.kind == "publish"
            && self.id == publication.id()
            && self.side == a.side
            && self.qbq_qubits == a.qbq_qubits
            && self.btc_sats == a.btc_sats
            && self.expires == a.expires
            && self.created.saturating_add(SKEW) >= a.created
    }
    fn digest(&self, key: &str) -> [u8; 32] {
        // Valid fields have fixed lengths or a small closed vocabulary.
        // Use length-delimited bytes, independent of JSON field ordering.
        let mut buf = Vec::with_capacity(key.len() + 256);
        for part in [key, &self.kind, &self.id, &self.side, &self.nonce] {
            buf.extend_from_slice(&(part.len() as u64).to_be_bytes());
            buf.extend_from_slice(part.as_bytes());
        }
        for n in [self.qbq_qubits, self.btc_sats, self.created, self.expires] {
            buf.extend_from_slice(&n.to_be_bytes());
        }
        tagged_parts(
            "QUBIQOIN/MARKET/v1/QBQ-BTC/intent",
            &[&Network::Mainnet.params().genesis_hash(), &buf],
        )
    }
}

pub fn sign(phrase: &RecoveryPhrase, action: Action) -> Result<Signed, &'static str> {
    action.validate()?;
    let keys = key(phrase);
    let key = hex::encode(keys.public().to_bytes());
    let sig = keys.sign_auth(&action.digest(&key)).map_err(|_| AUTH)?;
    Ok(Signed {
        action,
        key,
        ml: hex::encode(&sig.ml_sig[..]),
        slh: hex::encode(&sig.slh_sig[..]),
    })
}

impl Signed {
    pub fn id(&self) -> String {
        hex::encode(self.action.digest(&self.key))
    }
    pub fn owner(&self) -> Result<String, &'static str> {
        Ok(hex::encode(bundle(&self.key)?.key_id()))
    }
    pub fn verify(&self) -> Result<String, &'static str> {
        self.action.validate()?;
        verify(&self.key, &self.ml, &self.slh, || {
            self.action.digest(&self.key)
        })
    }
}

fn bundle(key: &str) -> Result<KeyBundle, &'static str> {
    if !is_hex(key, qubiqoin_crypto::pqdual::KEY_BUNDLE_LEN * 2) {
        return Err(AUTH);
    }
    KeyBundle::from_bytes(&hex::decode(key).map_err(|_| AUTH)?).map_err(|_| AUTH)
}

fn verify(
    key: &str,
    ml: &str,
    slh: &str,
    digest: impl FnOnce() -> [u8; 32],
) -> Result<String, &'static str> {
    let k = bundle(key)?;
    if !is_hex(ml, qubiqoin_crypto::pqdual::ML_SIG_LEN * 2)
        || !is_hex(slh, qubiqoin_crypto::pqdual::SLH_SIG_LEN * 2)
        || !verify_auth(
            &k,
            &digest(),
            &hex::decode(ml).map_err(|_| AUTH)?,
            &hex::decode(slh).map_err(|_| AUTH)?,
        )
    {
        return Err(AUTH);
    }
    Ok(hex::encode(k.key_id()))
}

impl Presence {
    fn digest(key: &str, at: u64) -> [u8; 32] {
        tagged_parts(
            "QUBIQOIN/MARKET/v1/QBQ-BTC/presence",
            &[
                &Network::Mainnet.params().genesis_hash(),
                key.as_bytes(),
                &at.to_be_bytes(),
            ],
        )
    }

    pub fn sign(phrase: &RecoveryPhrase, at: u64) -> Result<Self, &'static str> {
        let keys = key(phrase);
        let key = hex::encode(keys.public().to_bytes());
        let sig = keys.sign_auth(&Self::digest(&key, at)).map_err(|_| AUTH)?;
        Ok(Self {
            presence: at,
            key,
            ml: hex::encode(&sig.ml_sig[..]),
            slh: hex::encode(&sig.slh_sig[..]),
        })
    }

    pub fn verify(&self) -> Result<String, &'static str> {
        verify(&self.key, &self.ml, &self.slh, || {
            Self::digest(&self.key, self.presence)
        })
    }

    /// Replays cannot move the deadline. Future timestamps are never live.
    pub fn deadline(&self, now: u64) -> Option<u64> {
        let until = self.presence.checked_add(PRESENCE_TTL)?;
        (self.presence <= now && now < until).then_some(until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_lifetime_is_bounded_and_followups_cannot_extend_it() {
        let created = 1_800_000_000;
        let mut a = Action {
            kind: "publish".into(),
            id: String::new(),
            side: "buy".into(),
            qbq_qubits: 100_000_000,
            btc_sats: 2000,
            created,
            expires: created,
            nonce: "ad".repeat(16),
        };
        for span in [0, 1, 599, 2_592_001, 2_592_090, 2_592_091] {
            a.expires = created + span;
            assert!(a.fresh(created).is_err());
        }
        a.expires = u64::MAX;
        assert!(a.validate().is_err());
        for span in [600, 3600, 86400, 604800, 2_592_000] {
            a.expires = created + span;
            assert!(a.fresh(created).is_ok());
        }
        let publication = sign(&RecoveryPhrase::generate().unwrap(), a.clone()).unwrap();
        assert!(publication.verify().is_ok());
        a.id = publication.id();
        for kind in ["match", "cancel"] {
            a.kind = kind.into();
            a.created = created - SKEW;
            assert!(a.follows(&publication));
            assert!(a.fresh(created).is_ok());
            a.created = a.expires - 1;
            assert!(a.fresh(a.expires - 1).is_ok());
            assert!(a.fresh(a.expires).is_err());
            a.expires += 1;
            assert!(!a.follows(&publication));
            a.expires -= 1;
        }
    }

    #[test]
    fn signatures_bind_every_term_and_separate_payments() {
        let words = RecoveryPhrase::generate().unwrap();
        let action = Action {
            kind: "publish".into(),
            id: String::new(),
            side: "sell".into(),
            qbq_qubits: 100_000_000,
            btc_sats: 2000,
            created: 1_800_000_000,
            expires: 1_800_003_600,
            nonce: "ad".repeat(16),
        };
        let mut proof = sign(&words, action.clone()).unwrap();
        assert_eq!(proof.verify().unwrap(), identity(&words));
        let mut forged = Presence {
            presence: action.created,
            key: proof.key.clone(),
            ml: proof.ml.clone(),
            slh: proof.slh.clone(),
        };
        assert!(forged.verify().is_err());
        assert_eq!(forged.deadline(action.created - 1), None);
        assert_eq!(
            forged.deadline(action.created),
            Some(action.created + PRESENCE_TTL)
        );
        assert_eq!(forged.deadline(action.created + PRESENCE_TTL), None);
        forged.presence = u64::MAX;
        assert_eq!(forged.deadline(u64::MAX), None);
        assert_ne!(
            identity(&words),
            hex::encode(
                words
                    .master_seed("")
                    .secret_bundle(
                        Network::Mainnet,
                        &crate::KeyPath::new(0, crate::Purpose::Receive, 0)
                    )
                    .public()
                    .key_id()
            )
        );
        let id = proof.id();
        proof.action.btc_sats += 1;
        assert_ne!(proof.id(), id);
        assert!(proof.verify().is_err());
        proof.action = action.clone();
        proof.action.side = "buy".into();
        assert!(proof.verify().is_err());
        proof.action = action.clone();
        proof.action.expires += 10;
        assert!(proof.verify().is_err());
        proof.action = action.clone();
        proof.ml.truncate(100);
        assert!(proof.verify().is_err());
        assert!(action.fresh(action.created + 91).is_err());
        assert!(action.fresh(action.created - 91).is_err());
    }
}
