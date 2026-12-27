//! Experimental full-lot buy orders on Bitcoin regtest and QBQ devnet.
//!
//! Each order has its own P2WSH output. The buyer can withdraw it at any
//! time. This is an earmark, **not** a timelock, covenant or swap deposit.
//! Neither a publication nor a signed transaction proves funding. Check the
//! exact outpoint on a fresh validated snapshot before displaying an offer.
//! Remove spent outputs immediately, including local mempool spends.
//!
//! Use locally approved terms and a dedicated test key. The key controls
//! input, change, cancellation and the V3 timeout. This module never relays.
//! A caller must serialize spending decisions per outpoint, persist the
//! agreed trade and claim before rollover, and recheck before relay. A signed
//! transaction does not expire when the board removes an offer.

use crate::{
    Error, MIN_BTC_CONFIRMATIONS, MIN_BTC_SATS, Observation, Result,
    v3::{Agreement, BuyerClaim, NetworkPair, Trade, View},
};
use bitcoin::{
    Address, Amount, CompressedPublicKey, FeeRate, Network, OutPoint, ScriptBuf, Sequence,
    Transaction, TxIn, TxOut, Witness,
    absolute::LockTime,
    ecdsa,
    hashes::Hash,
    opcodes::all::{OP_CHECKSIG, OP_DROP},
    script::Builder,
    secp256k1::{Message, Secp256k1, SecretKey},
    sighash::{EcdsaSighashType, SighashCache},
};
use qubiqoin_core::{Hash32, emission::MAX_SUPPLY};
use qubiqoin_crypto::hash::tagged_parts;
use qubiqoin_wallet_core::{Wallet, market::LIFETIME};

const LAB: NetworkPair = NetworkPair::DevnetRegtest;
// A one-input rollover with a P2WSH deposit and a P2WPKH change output
// needs at most 162 vB. Leave room for 1 sat/vB plus non-dust change.
const MIN_RESERVE: u64 = 500;

/// Public fields of an independently authenticated buy order. The caller
/// verifies the maker and request ID. The BTC price excludes the fee reserve.
#[derive(Clone, Debug)]
pub struct Listing {
    pub request_id: Hash32,
    pub buyer_qbq: Hash32,
    pub buyer_btc: CompressedPublicKey,
    pub qbq_qubits: u64,
    pub btc_sats: u64,
    pub reserve_sats: u64,
    pub starts_at: u64,
    pub expires_at: u64,
}

pub struct Earmark {
    order: Listing,
    script: ScriptBuf,
    amount: Amount,
}

/// The exact locally approved V3 agreement and the buyer's signed claim.
pub struct Matched<'a> {
    pub agreement: &'a Agreement,
    pub claim: &'a BuyerClaim,
    pub buyer: &'a Wallet,
}

impl Earmark {
    pub fn new(order: Listing) -> Result<Self> {
        let amount = order
            .btc_sats
            .checked_add(order.reserve_sats)
            .filter(|n| *n <= Amount::MAX_MONEY.to_sat())
            .ok_or(Error::Terms("buy order value out of range"))?;
        if order.request_id == [0; 32]
            || order.buyer_qbq == [0; 32]
            || !(100_000..=MAX_SUPPLY).contains(&order.qbq_qubits)
            || order.btc_sats < MIN_BTC_SATS
            || !(MIN_RESERVE..=order.btc_sats / 4).contains(&order.reserve_sats)
            || order.starts_at < 500_000_000
            || order.expires_at > u64::from(u32::MAX)
            || !(600..=LIFETIME).contains(&order.expires_at.saturating_sub(order.starts_at))
        {
            return Err(Error::Terms("invalid lab buy order"));
        }
        let tag = tagged_parts(
            "Qubiqoin/swap/bid/regtest/v1",
            &[
                &LAB.qbq_genesis(),
                &LAB.btc_genesis().to_byte_array(),
                &order.request_id,
                &order.buyer_qbq,
                &order.buyer_btc.to_bytes(),
                &order.qbq_qubits.to_le_bytes(),
                &order.btc_sats.to_le_bytes(),
                &order.reserve_sats.to_le_bytes(),
                &order.starts_at.to_le_bytes(),
                &order.expires_at.to_le_bytes(),
            ],
        );
        let script = Builder::new()
            .push_slice(tag)
            .push_opcode(OP_DROP)
            .push_slice(order.buyer_btc.to_bytes())
            .push_opcode(OP_CHECKSIG)
            .into_script();
        Ok(Self {
            order,
            script,
            amount: Amount::from_sat(amount),
        })
    }

    pub fn address(&self) -> Address {
        Address::p2wsh(&self.script, Network::Regtest)
    }

    pub fn expected_btc(&self) -> TxOut {
        TxOut {
            value: self.amount,
            script_pubkey: self.address().script_pubkey(),
        }
    }

    fn owner_script(&self) -> ScriptBuf {
        Address::p2wpkh(&self.order.buyer_btc, Network::Regtest).script_pubkey()
    }

    fn active(&self, view: &impl View) -> Result<()> {
        let now = view.now();
        let mtp = view.btc_mtp()?;
        if view.qbq_genesis()? != LAB.qbq_genesis()
            || view.btc_genesis()? != LAB.btc_genesis()
            || now.abs_diff(mtp) > 7200
            || now < self.order.starts_at
            || now.max(mtp) >= self.order.expires_at
        {
            return Err(Error::State(
                "wrong network, stale snapshot or inactive buy order",
            ));
        }
        Ok(())
    }

    fn input(view: &impl View, point: OutPoint) -> Result<TxOut> {
        if view.btc_genesis()? != LAB.btc_genesis()
            || point.txid == bitcoin::Txid::all_zeros()
            || point.vout == u32::MAX
        {
            return Err(Error::Funding("expected a regtest outpoint"));
        }
        match view.btc(point)? {
            Observation::Unspent {
                output,
                confirmations,
            } if confirmations >= MIN_BTC_CONFIRMATIONS && output.value <= Amount::MAX_MONEY => {
                Ok(output)
            }
            _ => Err(Error::Funding(
                "missing, spent or unconfirmed regtest buy input",
            )),
        }
    }

    /// Sign a one-input self-transfer. The new output is always index zero.
    pub fn fund(
        &self,
        view: &impl View,
        point: OutPoint,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<Transaction> {
        self.active(view)?;
        let previous = Self::input(view, point)?;
        if previous.script_pubkey != self.owner_script()
            || !view.bitcoin_deposits(&self.expected_btc())?.is_empty()
        {
            return Err(Error::Funding("wrong source or existing buy deposit"));
        }
        self.spend(point, previous, Some(self.expected_btc()), key, rate)
    }

    /// Only a unique, deeply confirmed, unspent order output is eligible.
    /// This check says nothing about maker presence or a matched swap.
    pub fn verify_funding(&self, view: &impl View, point: OutPoint) -> Result<()> {
        self.active(view)?;
        if Self::input(view, point)? != self.expected_btc()
            || view.bitcoin_deposits(&self.expected_btc())? != [point]
        {
            return Err(Error::Funding("missing or ambiguous buy order backing"));
        }
        Ok(())
    }

    /// BTC-only cancellation. An expired listing, an extra transfer to the
    /// same script or an unavailable QBQ node must never block recovery.
    pub fn cancel(
        &self,
        view: &impl View,
        point: OutPoint,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<Transaction> {
        let previous = Self::input(view, point)?;
        if previous != self.expected_btc() {
            return Err(Error::Funding("unexpected buy deposit"));
        }
        self.spend(point, previous, None, key, rate)
    }

    /// Move this exact order into an independently reconstructed V3 HTLC
    /// only after its seller rollover, buyer claim and refund key all pass.
    /// The same snapshot must cover the earmark AND V3 deposit histories.
    /// A single-script adapter must return an error for an untracked script.
    pub fn rollover(
        &self,
        view: &impl View,
        point: OutPoint,
        matched: Matched<'_>,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<Transaction> {
        self.verify_funding(view, point)?;
        let terms = &matched.agreement.swap;
        if terms.qbq_qubits != self.order.qbq_qubits
            || terms.btc_sats != self.order.btc_sats
            || terms.buyer_qbq != hex::encode(self.order.buyer_qbq)
            || terms.buyer_btc != self.order.buyer_btc.to_string()
            || terms.listed_at < self.order.starts_at
            || view.qbq_mtp()? >= self.order.expires_at
        {
            return Err(Error::Terms("V3 trade does not match the buy order"));
        }
        let trade = Trade::for_pair(LAB, matched.agreement)?;
        let payout = trade.protected_bitcoin_deposit(
            matched.buyer,
            view,
            trade.expected_rollover(),
            key,
            matched.claim,
        )?;
        // Claim verification can run through a short order's expiry.
        self.active(view)?;
        self.spend(point, self.expected_btc(), Some(payout), key, rate)
    }

    // Private by design. A caller cannot specify a payout or provide a
    // transaction to sign. The unused reserve goes back to the owner.
    fn spend(
        &self,
        point: OutPoint,
        previous: TxOut,
        fixed: Option<TxOut>,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<Transaction> {
        let secp = Secp256k1::signing_only();
        let public = self.order.buyer_btc;
        if CompressedPublicKey(key.public_key(&secp)) != public {
            return Err(Error::Spend("wrong buy order key"));
        }
        let from_bid = previous == self.expected_btc();
        let witness = |signature: &[u8]| {
            let mut w = Witness::new();
            w.push(signature);
            if from_bid {
                w.push(self.script.as_bytes());
            } else {
                w.push(public.to_bytes());
            }
            w
        };
        let mut tx = Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![TxIn {
                previous_output: point,
                sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
                witness: witness(&[0; 73]),
                ..Default::default()
            }],
            output: fixed.into_iter().collect(),
        };
        let fee = |tx: &Transaction| {
            rate.fee_vb(tx.vsize() as u64)
                .filter(|f| *f > Amount::ZERO && f.to_sat() <= self.order.btc_sats / 4)
                .ok_or(Error::Spend("invalid buy order fee"))
        };
        let remaining = previous
            .value
            .checked_sub(tx.output.first().map_or(Amount::ZERO, |o| o.value))
            .ok_or(Error::Spend("insufficient funds for buy order"))?;
        if tx.output.is_empty() || remaining != fee(&tx)? {
            tx.output.push(TxOut {
                value: Amount::ZERO,
                script_pubkey: self.owner_script(),
            });
            let cost = fee(&tx)?;
            let change = tx
                .output
                .last_mut()
                .ok_or(Error::Spend("missing buyer payout"))?;
            change.value = remaining
                .checked_sub(cost)
                .filter(|n| *n >= change.script_pubkey.minimal_non_dust())
                .ok_or(Error::Spend("insufficient fee reserve or dust change"))?;
        }
        let kind = EcdsaSighashType::All;
        let mut cache = SighashCache::new(&tx);
        let digest = if from_bid {
            cache
                .p2wsh_signature_hash(0, &self.script, previous.value, kind)
                .map_err(|_| Error::Spend("regtest earmark signature hash"))?
        } else {
            cache
                .p2wpkh_signature_hash(0, &previous.script_pubkey, previous.value, kind)
                .map_err(|_| Error::Spend("regtest funding signature hash"))?
        };
        let signature = secp.sign_ecdsa(&Message::from_digest(digest.to_byte_array()), key);
        let sig = ecdsa::Signature {
            signature,
            sighash_type: kind,
        };
        tx.input[0].witness = witness(&sig.to_vec());
        Ok(tx)
    }
}
