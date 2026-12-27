//! Experimental QBQ devnet / Bitcoin regtest two-chain contracts.
//!
//! Each participant independently reconstructs the same two scripts. The
//! seller reveals a one-use secret by taking bitcoin. The buyer can then
//! spend the QBQ after the 49-day lock. No branch can spend QBQ sooner.
//! Cancellation only removes a listing. It has no consensus effect.
//! See the crate README for the timing, chain trust boundary and recovery.
//! The separate [`v3`] API holds only the seller's QBQ for 49 days and
//! negotiates a new swap after that deposit matures.
#![forbid(unsafe_code)]

use bitcoin::absolute::LockTime;
use bitcoin::opcodes::all::{
    OP_CHECKSIG, OP_CLTV, OP_DROP, OP_ELSE, OP_ENDIF, OP_EQUALVERIFY, OP_IF, OP_SHA256, OP_SIZE,
};
use bitcoin::script::Builder;
use bitcoin::{Amount, CompressedPublicKey, ScriptBuf, TxOut as BtcOutput};
use qubiqoin_core::address::Address;
use qubiqoin_core::emission::MAX_SUPPLY;
use qubiqoin_core::policy::{Branch, Policy};
use qubiqoin_core::{Hash32, Network, Transaction, TxOut};
use qubiqoin_crypto::hash::sha256;
use qubiqoin_wallet_core::descriptor::Descriptor;
use serde::{Deserialize, Serialize};

pub use bitcoin;

pub mod bid;
pub mod escrow;
mod settlement;
pub mod v3;
pub use settlement::{ChainView, Leg, Observation, Progress};

pub const DAY: u64 = 86_400;
pub const HOLD: u64 = 49 * DAY;
pub const GRACE: u64 = DAY;
pub const CLAIM_MARGIN: u64 = 6 * 3_600;
pub const MIN_QBQ_CONFIRMATIONS: u32 = 6;
pub const MIN_BTC_CONFIRMATIONS: u32 = 6;
// Keep room for funding and P2WSH claim fees at 2 sat/vB under the
// desktop's 25% fee cap. Always check the actual PSBT before funding.
pub const MIN_BTC_SATS: u64 = 2_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid swap terms: {0}")]
    Terms(&'static str),
    #[error("missing or mismatched funding output on {0}")]
    Funding(&'static str),
    #[error("invalid swap state: {0}")]
    State(&'static str),
    #[error("failed to build transaction: {0}")]
    Spend(&'static str),
    #[error(transparent)]
    Wallet(#[from] qubiqoin_wallet_core::WalletError),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Public data only. A key on QBQ is a key *id*, not an address or a policy
/// commitment. The seller sells QBQ and the buyer sells BTC. The seller
/// chooses a fresh, secret, random preimage for every single contract.
#[derive(Clone, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub qbq_qubits: u64,
    pub btc_sats: u64,
    pub listed_at: u64,
    pub hashlock: String,
    pub seller_qbq: String,
    pub buyer_qbq: String,
    pub seller_btc: String,
    pub buyer_btc: String,
}

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
pub struct Preview {
    pub qbq_address: String,
    pub qbq_descriptor: String,
    pub qbq_policy: String,
    pub btc_address: String,
    /// P2WSH witness script, in hex.
    pub btc_script: String,
    pub qbq_claim_at: u64,
    pub qbq_refund_at: u64,
    pub btc_refund_at: u64,
    pub btc_claim_before: u64,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Deposits {
    pub qbq_txid: String,
    pub qbq_index: u32,
    pub btc_txid: String,
    pub btc_index: u32,
}

/// Validated, immutable scripts. Only test network addresses are produced.
#[derive(Debug, Clone)]
pub struct Contract {
    terms: Terms,
    hashlock: Hash32,
    seller_qbq: Hash32,
    buyer_qbq: Hash32,
    seller_btc: CompressedPublicKey,
    buyer_btc: CompressedPublicKey,
    btc_lock: LockTime,
    btc_script: ScriptBuf,
    qbq_policy: Policy,
    claim: u8,
    refund: u8,
}

fn nonzero_hex(s: &str) -> Result<Hash32> {
    let mut b = [0; 32];
    if s.len() != 64
        || hex::decode_to_slice(s, &mut b).is_err()
        || b == [0; 32]
        || hex::encode(b) != s
    {
        return Err(Error::Terms("expected 32 nonzero bytes in lowercase hex"));
    }
    Ok(b)
}

fn key(s: &str) -> Result<CompressedPublicKey> {
    if s.len() == 66
        && let Ok(pk) = s.parse::<CompressedPublicKey>()
        && pk.to_string() == s
    {
        return Ok(pk);
    }
    Err(Error::Terms(
        "expected a compressed Bitcoin public key in lowercase hex",
    ))
}

impl Contract {
    /// Builds scripts only. Use the chain checks before funding or taking
    /// an offer. Local time or a remote order book cannot prove a deposit.
    pub fn new(terms: &Terms) -> Result<Self> {
        if !(100_000..=MAX_SUPPLY).contains(&terms.qbq_qubits)
            || !(MIN_BTC_SATS..=Amount::MAX_MONEY.to_sat()).contains(&terms.btc_sats)
        {
            return Err(Error::Terms(
                "amount out of range (min 100000 qubits and 2000 sat)",
            ));
        }
        if !(500_000_000..=u32::MAX as u64 - HOLD - GRACE).contains(&terms.listed_at) {
            return Err(Error::Terms("listing time must be Unix seconds"));
        }
        let hashlock = nonzero_hex(&terms.hashlock)?;
        if hashlock == sha256(&[0; 32]) {
            return Err(Error::Terms("a zero preimage is public"));
        }
        let seller_qbq = nonzero_hex(&terms.seller_qbq)?;
        let buyer_qbq = nonzero_hex(&terms.buyer_qbq)?;
        let seller_btc = key(&terms.seller_btc)?;
        let buyer_btc = key(&terms.buyer_btc)?;
        if seller_qbq == buyer_qbq || seller_btc == buyer_btc {
            return Err(Error::Terms("the two participants must use different keys"));
        }

        let unlock = terms.listed_at + HOLD;
        let receive = Branch::threshold(1, &[buyer_qbq])
            .with_hashlock(hashlock)
            .with_after_time(unlock);
        let recover = Branch::threshold(1, &[seller_qbq]).with_after_time(unlock + GRACE);
        let qbq_policy = Policy::new(vec![receive.clone(), recover.clone()])
            .map_err(|_| Error::Terms("invalid QBQ policy"))?;
        let index = |branch: &Branch| {
            qbq_policy
                .branch_index(branch)
                .ok_or(Error::Terms("missing QBQ branch"))
        };
        let claim = index(&receive)?;
        let refund = index(&recover)?;

        let btc_lock = LockTime::from_time((terms.listed_at + DAY) as u32)
            .map_err(|_| Error::Terms("invalid Bitcoin lock time"))?;
        // Bitcoin P2WSH HTLC. The script follows the branch convention
        // of Genoryn Krypton krypton-swap (see NOTICE), with time-based
        // BIP65 instead of block height and reversed secret ownership.
        let btc_script = Builder::new()
            .push_opcode(OP_IF)
            .push_opcode(OP_SIZE)
            .push_int(32)
            .push_opcode(OP_EQUALVERIFY)
            .push_opcode(OP_SHA256)
            .push_slice(hashlock)
            .push_opcode(OP_EQUALVERIFY)
            .push_slice(seller_btc.to_bytes())
            .push_opcode(OP_ELSE)
            .push_lock_time(btc_lock)
            .push_opcode(OP_CLTV)
            .push_opcode(OP_DROP)
            .push_slice(buyer_btc.to_bytes())
            .push_opcode(OP_ENDIF)
            .push_opcode(OP_CHECKSIG)
            .into_script();

        Ok(Self {
            terms: terms.clone(),
            hashlock,
            seller_qbq,
            buyer_qbq,
            seller_btc,
            buyer_btc,
            btc_lock,
            btc_script,
            qbq_policy,
            claim,
            refund,
        })
    }

    pub fn preview(&self) -> Preview {
        let network = Network::Devnet;
        let btc_refund_at = self.btc_lock.to_consensus_u32() as u64;
        Preview {
            qbq_address: Address::new(network, self.qbq_policy.commitment()).encode(),
            qbq_descriptor: Descriptor::from_policy(&self.qbq_policy).encode(network),
            qbq_policy: hex::encode(self.qbq_policy.encode()),
            btc_address: bitcoin::Address::p2wsh(&self.btc_script, bitcoin::Network::Regtest)
                .to_string(),
            btc_script: hex::encode(&self.btc_script),
            qbq_claim_at: self.terms.listed_at + HOLD,
            qbq_refund_at: self.terms.listed_at + HOLD + GRACE,
            btc_refund_at,
            btc_claim_before: btc_refund_at - CLAIM_MARGIN,
        }
    }

    fn expected_qbq(&self) -> TxOut {
        TxOut::Pay {
            value: self.terms.qbq_qubits,
            commitment: self.qbq_policy.commitment(),
        }
    }

    fn expected_btc(&self) -> BtcOutput {
        BtcOutput {
            value: Amount::from_sat(self.terms.btc_sats),
            script_pubkey: self.btc_script.to_p2wsh(),
        }
    }
}

pub fn preview(terms: &Terms) -> Result<Preview> {
    Ok(Contract::new(terms)?.preview())
}

/// Compare exact scripts and integer amounts of two serialized funding
/// transactions. The result identifies candidate outpoints only. It cannot
/// establish inclusion, valid signatures, confirmations or spend status.
pub fn check_deposits(
    terms: &Terms,
    qbq_tx_hex: &str,
    qbq_index: u32,
    btc_tx_hex: &str,
    btc_index: u32,
) -> Result<Deposits> {
    let contract = Contract::new(terms)?;
    let qbq_err = || Error::Funding("QBQ devnet");
    let btc_err = || Error::Funding("Bitcoin regtest");
    if qbq_tx_hex.len() > 2 * qubiqoin_core::params::MAX_TX_BYTES {
        return Err(qbq_err());
    }
    if btc_tx_hex.len() > 2 * 4_000_000 {
        return Err(btc_err());
    }
    let qtx = Transaction::from_bytes(&hex::decode(qbq_tx_hex).map_err(|_| qbq_err())?)
        .map_err(|_| qbq_err())?;
    if qtx.outputs.get(qbq_index as usize) != Some(&contract.expected_qbq()) {
        return Err(qbq_err());
    }
    let btx: bitcoin::Transaction =
        bitcoin::consensus::deserialize(&hex::decode(btc_tx_hex).map_err(|_| btc_err())?)
            .map_err(|_| btc_err())?;
    if btx.input.is_empty()
        || btx.is_coinbase()
        || btx.output.get(btc_index as usize) != Some(&contract.expected_btc())
    {
        return Err(btc_err());
    }
    Ok(Deposits {
        qbq_txid: hex::encode(qtx.txid()),
        qbq_index,
        btc_txid: btx.compute_txid().to_string(),
        btc_index,
    })
}
