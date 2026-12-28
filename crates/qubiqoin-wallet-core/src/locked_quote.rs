//! V2 ownership attestations for previously funded timelocks.
//! No spend authorization, contract creation, withdrawal or claim is signed here.
use crate::{
    Wallet,
    market::{LIFETIME, SKEW, is_hex},
};
use qubiqoin_core::{Network, policy::Policy, tx::TxOut};
use qubiqoin_crypto::{
    hash::tagged_parts,
    pqdual::{self, KeyBundle},
};
use serde::{Deserialize, Serialize};

pub const HOLD: u64 = 49 * 86400;
const BAD: &str = "Invalid locked quote terms.";
const WRONG: &str = "Expected the original owner of the backed-up time lock.";
const BITCOIN: &[u8] = b"000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f";
const MAX: u64 = 2_100_000_000_000_000;
type Check<T> = Result<T, &'static str>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub side: String,
    pub owner: String,
    pub txid: String,
    pub vout: u32,
    pub qbq_qubits: u64,
    pub btc_sats: u64,
    pub created: u64,
    pub expires: u64,
    pub unlock: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub version: u8,
    pub kind: String,
    pub terms: Terms,
    pub at: u64,
    pub counter: String,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub intent: Intent,
    pub key: String,
    pub signature: String,
}
impl Terms {
    pub fn validate(&self) -> Check<()> {
        let valid_owner = match self.side.as_str() {
            "sell" => {
                is_hex(&self.owner, 64)
                    && self.owner.bytes().any(|c| c != b'0')
                    && self.unlock.saturating_sub(self.created) >= HOLD
            }
            "buy" => {
                is_hex(&self.owner, 66)
                    && (self.owner.starts_with("02") || self.owner.starts_with("03"))
            }
            _ => false,
        };
        if !valid_owner
            || !is_hex(&self.txid, 64)
            || self.txid.bytes().all(|c| c == b'0')
            || self.vout == u32::MAX
            || !(100_000..=MAX).contains(&self.qbq_qubits)
            || !(2_000..=MAX).contains(&self.btc_sats)
            || self.created < 500_000_000
            || self.unlock > 4_102_444_800
            || self.unlock <= self.expires
            || !(600..=LIFETIME).contains(&self.expires.saturating_sub(self.created))
        {
            return Err(BAD);
        }
        Ok(())
    }
    pub fn id(&self) -> String {
        hex::encode(tagged_parts(
            "Qubiqoin/locked-quote/mainnet/v2/terms",
            &[
                &Network::Mainnet.params().genesis_hash(),
                BITCOIN,
                self.side.as_bytes(),
                self.owner.as_bytes(),
                self.txid.as_bytes(),
                &self.vout.to_le_bytes(),
                &self.qbq_qubits.to_le_bytes(),
                &self.btc_sats.to_le_bytes(),
                &self.created.to_le_bytes(),
                &self.expires.to_le_bytes(),
                &self.unlock.to_le_bytes(),
            ],
        ))
    }
}
impl Intent {
    pub fn validate(&self, now: u64) -> Check<()> {
        let o = &self.terms;
        o.validate()?;
        if self.version != 2
            || self.at.abs_diff(now) > SKEW
            || self.at < o.created
            || self.at >= o.expires
            || now >= o.expires
        {
            return Err(BAD);
        }
        match self.kind.as_str() {
            "list"
                if self.counter.is_empty()
                    && o.created == self.at
                    && (o.side != "sell" || o.unlock.saturating_sub(now) >= HOLD) =>
            {
                Ok(())
            }
            "cancel" if self.counter.is_empty() => Ok(()),
            "reserve" if is_hex(&self.counter, 64) && self.counter != o.id() => Ok(()),
            _ => Err(BAD),
        }
    }
    pub fn digest(&self) -> [u8; 32] {
        tagged_parts(
            "Qubiqoin/locked-quote/mainnet/v2/owner",
            &[
                &[self.version],
                self.kind.as_bytes(),
                self.terms.id().as_bytes(),
                &self.at.to_le_bytes(),
                self.counter.as_bytes(),
            ],
        )
    }
}

impl Proof {
    pub fn verify_qbq(&self) -> Check<()> {
        let terms = &self.intent.terms;
        self.intent.validate(self.intent.at)?;
        if terms.side != "sell"
            || !is_hex(&self.key, pqdual::KEY_BUNDLE_LEN * 2)
            || !is_hex(
                &self.signature,
                (pqdual::ML_SIG_LEN + pqdual::SLH_SIG_LEN) * 2,
            )
        {
            return Err(WRONG);
        }
        let bundle = KeyBundle::from_bytes(&hex::decode(&self.key).map_err(|_| WRONG)?)
            .map_err(|_| WRONG)?;
        let bytes = hex::decode(&self.signature).map_err(|_| WRONG)?;
        let (ml, slh) = bytes.split_at(pqdual::ML_SIG_LEN);
        if hex::encode(bundle.key_id()) != terms.owner
            || !pqdual::verify_auth(&bundle, &self.intent.digest(), ml, slh)
        {
            return Err(WRONG);
        }
        Ok(())
    }
}

impl Wallet {
    /// Called only after a local review. The server repeats output and depth checks.
    /// Keep cancellation available when an earlier output disappears in a reorg.
    pub fn prove_locked_quote(&self, intent: Intent) -> Check<Proof> {
        intent.validate(qubiqoin_core::now())?;
        let o = &intent.terms;
        if o.side != "sell"
            || self.network() != Network::Mainnet
            || self.is_locked()
            || self.is_watch_only()
        {
            return Err(WRONG);
        }
        let key: [u8; 32] = hex::decode(&o.owner)
            .map_err(|_| WRONG)?
            .try_into()
            .map_err(|_| WRONG)?;
        let policy = Policy::timelock_time(1, &[key], o.unlock).map_err(|_| WRONG)?;
        let commit = policy.commitment();
        let contract = self
            .contracts()
            .iter()
            .find(|c| {
                c.commitment == commit
                    && c.backup_confirmed
                    && c.own_keys.len() == 1
                    && c.own_keys[0].key_id == key
            })
            .ok_or(WRONG)?;
        if intent.kind != "cancel"
            && !self.contract_outputs(&commit).iter().any(|coin| {
                !coin.reward
                    && hex::encode(coin.outpoint.txid) == o.txid
                    && coin.outpoint.index == o.vout
                    && coin.output
                        == TxOut::Pay {
                            value: o.qbq_qubits,
                            commitment: commit,
                        }
                    && self
                        .height()
                        .is_some_and(|h| h.saturating_sub(coin.height) >= 5)
            })
        {
            return Err("No matching confirmed time lock in this wallet.");
        }
        let secret = self
            .master()
            .map_err(|_| WRONG)?
            .secret_bundle(self.network(), &contract.own_keys[0].path);
        if secret.public().key_id() != key {
            return Err(WRONG);
        }
        let sig = secret.sign_auth(&intent.digest()).map_err(|_| WRONG)?;
        Ok(Proof {
            intent,
            key: hex::encode(secret.public().to_bytes()),
            signature: format!(
                "{}{}",
                hex::encode(&sig.ml_sig[..]),
                hex::encode(&sig.slh_sig[..])
            ),
        })
    }
}
