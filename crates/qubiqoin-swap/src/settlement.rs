//! A snapshot of *validated*, locally selected chains, never data supplied
//! by the other participant. No JSON deserializer for chain observations.
use crate::{
    CLAIM_MARGIN, Contract, DAY, Deposits, Error, GRACE, HOLD, MIN_BTC_CONFIRMATIONS,
    MIN_QBQ_CONFIRMATIONS, Result, nonzero_hex,
};
use bitcoin::absolute::LockTime;
use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Message, Secp256k1, SecretKey};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use bitcoin::{
    Amount, CompressedPublicKey, FeeRate, OutPoint as BtcPoint, ScriptBuf, Sequence,
    Transaction as BtcTx, TxIn, TxOut as BtcOutput, Witness,
};
use qubiqoin_core::{Hash32, Network, OutPoint, Transaction, TxOut, policy::Policy};
use qubiqoin_crypto::hash::sha256;
use qubiqoin_wallet_core::{Plan, Wallet};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Assumes immutable snapshots from a devnet node and Bitcoin Core
/// regtest. Use a fresh snapshot to sign or broadcast, including after a
/// reorg. An unreachable node must return an error rather than Missing.
pub trait ChainView {
    fn qbq_mtp(&self) -> Result<u64>;
    fn btc_mtp(&self) -> Result<u64>;
    /// Current local time. Never sourced from the order book.
    fn now(&self) -> u64;
    fn qbq(&self, outpoint: OutPoint) -> Result<Observation<TxOut, Transaction>>;
    fn btc(&self, outpoint: BtcPoint) -> Result<Observation<BtcOutput, BtcTx>>;
}

#[derive(Clone)]
pub enum Observation<Output, Tx> {
    /// The funding transaction is not on our best chain.
    Missing,
    /// A mature output, excluding rewards. Zero confirmations means pending.
    Unspent { output: Output, confirmations: u32 },
    /// Best-chain or pending spend, including the witness. Count the
    /// confirmations of the spend here, not of its funding transaction.
    Spent {
        output: Output,
        spend: Tx,
        confirmations: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leg {
    Missing,
    Confirming,
    Locked,
    Spending,
    Claimed,
    Refunded,
}

/// A cached display summary. Always recalculate before any action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub qbq: Leg,
    pub btc: Leg,
    /// Both exact outpoints are deeply confirmed, with time for a reveal.
    pub can_claim_btc: bool,
    pub can_claim_qbq: bool,
    pub can_refund_btc: bool,
    pub can_refund_qbq: bool,
    pub settled: bool,
}

impl Deposits {
    pub fn qbq_point(&self) -> Result<OutPoint> {
        Ok(OutPoint {
            txid: nonzero_hex(&self.qbq_txid)?,
            index: self.qbq_index,
        })
    }

    pub fn btc_point(&self) -> Result<BtcPoint> {
        // A txid's spelling must also be canonical in ticket deduplication.
        // Bitcoin's parser accepts uppercase and an all-zero hash.
        nonzero_hex(&self.btc_txid).map_err(|_| Error::Funding("Bitcoin txid"))?;
        Ok(BtcPoint::new(
            self.btc_txid
                .parse()
                .map_err(|_| Error::Funding("Bitcoin txid"))?,
            self.btc_index,
        ))
    }
}

fn inspect<O: PartialEq, T>(
    observation: Observation<O, T>,
    expected: O,
    depth: u32,
    classify: impl FnOnce(&T) -> Result<Leg>,
) -> Result<Leg> {
    match observation {
        Observation::Missing => Ok(Leg::Missing),
        Observation::Unspent {
            output,
            confirmations,
        } if output == expected => Ok(if confirmations < depth {
            Leg::Confirming
        } else {
            Leg::Locked
        }),
        Observation::Spent {
            output,
            spend,
            confirmations,
        } if output == expected => {
            let branch = classify(&spend)?;
            Ok(if confirmations < depth {
                Leg::Spending
            } else {
                branch
            })
        }
        _ => Err(Error::Funding("selected outpoint")),
    }
}

impl Contract {
    /// Check one funding output against the native policy before BTC funding.
    pub fn qbq_leg(&self, view: &impl ChainView, point: OutPoint) -> Result<Leg> {
        inspect(
            view.qbq(point)?,
            self.expected_qbq(),
            MIN_QBQ_CONFIRMATIONS,
            |tx| {
                let witness = tx
                    .inputs
                    .iter()
                    .zip(&tx.witnesses)
                    .find(|(p, _)| **p == point)
                    .map(|(_, w)| w)
                    .filter(|w| w.policy == self.qbq_policy.encode())
                    .ok_or(Error::State("wrong QBQ spend"))?;
                if witness.branch == self.claim
                    && witness
                        .preimage
                        .is_some_and(|s| sha256(&s) == self.hashlock)
                {
                    Ok(Leg::Claimed)
                } else if witness.branch == self.refund && witness.preimage.is_none() {
                    Ok(Leg::Refunded)
                } else {
                    Err(Error::State("invalid QBQ spend path"))
                }
            },
        )
    }

    pub(super) fn btc_leg(
        &self,
        view: &impl ChainView,
        point: BtcPoint,
    ) -> Result<(Leg, Option<Zeroizing<Hash32>>)> {
        let mut preimage = None;
        let leg = inspect(
            view.btc(point)?,
            self.expected_btc(),
            MIN_BTC_CONFIRMATIONS,
            |tx| {
                let w = tx
                    .input
                    .iter()
                    .find(|i| i.previous_output == point)
                    .map(|i| &i.witness)
                    .filter(|w| w.last() == Some(self.btc_script.as_bytes()))
                    .ok_or(Error::State("wrong BTC spend"))?;
                // Bitcoin consensus also accepts non-minimal truthy selectors.
                // Branch positions differ, so never take an unrelated 32-byte
                // witness item as evidence of the preimage.
                let selector = w
                    .len()
                    .checked_sub(2)
                    .and_then(|n| w.nth(n))
                    .ok_or(Error::State("missing BTC selector"))?;
                let truthy = selector
                    .iter()
                    .enumerate()
                    .any(|(i, b)| *b != 0 && !(i + 1 == selector.len() && *b == 0x80));
                if !truthy && w.len() == 3 {
                    return Ok(Leg::Refunded);
                }
                let secret: Hash32 = w
                    .nth(1)
                    .and_then(|s| s.try_into().ok())
                    .filter(|s: &Hash32| truthy && w.len() == 4 && sha256(s) == self.hashlock)
                    .ok_or(Error::State("invalid BTC spend path"))?;
                preimage = Some(Zeroizing::new(secret));
                Ok(Leg::Claimed)
            },
        )?;
        Ok((leg, preimage))
    }

    fn safe_window(&self, view: &impl ChainView, from: u64, before: u64) -> Result<bool> {
        let now = view.now();
        let qtime = view.qbq_mtp()?;
        let btime = view.btc_mtp()?;
        Ok(now >= from
            && now.abs_diff(qtime) <= 7200
            && now.abs_diff(btime) <= 7200
            && now.max(qtime).max(btime) < before)
    }

    /// The Bitcoin refund path depends solely on its own chain. The caller
    /// must obtain a fresh UTXO and MTP from the same validated regtest tip.
    /// A missing or pending output is never evidence that a refund is safe.
    pub fn check_btc_refund(
        &self,
        observation: &Observation<BtcOutput, BtcTx>,
        btc_mtp: u64,
    ) -> Result<()> {
        let Observation::Unspent {
            output,
            confirmations,
        } = observation
        else {
            return Err(Error::State("Bitcoin deposit is missing or already spent"));
        };
        if *output != self.expected_btc() {
            return Err(Error::Funding("Bitcoin refund"));
        }
        if *confirmations < MIN_BTC_CONFIRMATIONS {
            return Err(Error::State("wait for six Bitcoin deposit confirmations"));
        }
        if !self.btc_refund_open(btc_mtp) {
            return Err(Error::State(
                "Bitcoin median time has not passed the refund deadline",
            ));
        }
        Ok(())
    }

    fn btc_refund_open(&self, mtp: u64) -> bool {
        // BIP113 checks nLockTime < previous MTP. QScript uses <=.
        mtp > u64::from(self.btc_lock.to_consensus_u32())
    }

    /// Display and sign from the same locally validated observations. A
    /// cancellation flag is deliberately absent. There is no early unlock.
    pub fn progress(&self, view: &impl ChainView, ids: &Deposits) -> Result<Progress> {
        let qbq = self.qbq_leg(view, ids.qbq_point()?)?;
        let (btc, _) = self.btc_leg(view, ids.btc_point()?)?;
        let start = self.terms.listed_at;
        let qbq_mtp = view.qbq_mtp()?;
        Ok(Progress {
            qbq,
            btc,
            can_claim_btc: qbq == Leg::Locked
                && btc == Leg::Locked
                && self.safe_window(view, start, start + DAY - CLAIM_MARGIN)?,
            can_claim_qbq: qbq == Leg::Locked && btc == Leg::Claimed && qbq_mtp >= start + HOLD,
            can_refund_btc: btc == Leg::Locked && self.btc_refund_open(view.btc_mtp()?),
            can_refund_qbq: qbq == Leg::Locked
                && matches!(btc, Leg::Locked | Leg::Refunded)
                && qbq_mtp >= start + HOLD + GRACE,
            settled: qbq == Leg::Claimed && btc == Leg::Claimed,
        })
    }

    /// Check the proposed listing time *at admission*, including its
    /// minimum remaining hold. A stale preview cannot be backdated and
    /// republished. Admission should also reserve each outpoint, hash and
    /// participant-key pair once, durably, in the caller's order book.
    pub fn admit(&self, view: &impl ChainView, point: OutPoint) -> Result<()> {
        let start = self.terms.listed_at;
        let now = view.now();
        let mtp = view.qbq_mtp()?;
        if start < now.max(mtp)
            || start > now.saturating_add(7200)
            || now.abs_diff(mtp) > 7200
            || self.qbq_leg(view, point)? != Leg::Locked
        {
            return Err(Error::State(
                "QBQ must be prefunded for the entire listing period",
            ));
        }
        Ok(())
    }

    /// Allow prefunding up to two hours before the scheduled admission.
    /// The seller still cannot reveal until the advertised start time.
    pub fn bitcoin_deposit(&self, view: &impl ChainView, point: OutPoint) -> Result<BtcOutput> {
        // Once admission closes a fresh payment could only become a
        // cancelled recovery ticket. Never prepare that second deposit.
        self.admit(view, point)?;
        let now = view.now();
        if now >= self.terms.listed_at || view.btc_mtp()?.abs_diff(now) > 7200 {
            return Err(Error::State(
                "QBQ funding or remaining BTC time is insufficient",
            ));
        }
        Ok(self.expected_btc())
    }

    pub(super) fn ensure_role(&self, wallet: &Wallet, expected: Hash32) -> Result<()> {
        if wallet.network() != Network::Devnet || wallet.is_watch_only() || wallet.is_locked() {
            return Err(Error::State("an unlocked devnet wallet is required"));
        }
        let record = wallet
            .contracts()
            .iter()
            .find(|r| r.commitment == self.qbq_policy.commitment())
            .ok_or(Error::State("import the QBQ descriptor first"))?;
        if record.own_keys.len() != 1 || record.own_keys[0].key_id != expected {
            return Err(Error::State("incorrect or shared contract key"));
        }
        Ok(())
    }

    /// A normal wallet funding plan, including the wallet's external
    /// descriptor-backup gate. The wallet must save the secret before use.
    pub fn plan_qbq_deposit(&self, wallet: &mut Wallet, now: u64, rate: u64) -> Result<Plan> {
        self.ensure_role(wallet, self.seller_qbq)?;
        let start = self.terms.listed_at;
        let commitment = self.qbq_policy.commitment();
        let pending = wallet.pending_in_order().iter().any(|p| {
            p.tx.outputs
                .iter()
                .any(|out| out.commitment() == Some(&commitment))
        });
        if !wallet.knows_preimage(&self.hashlock)
            || pending
            || !wallet.contract_outputs(&commitment).is_empty()
            || now.abs_diff(wallet.median_time_past()) > 7200
            || now >= start
            || start < now.max(wallet.median_time_past())
            || start > now.saturating_add(7200)
        {
            return Err(Error::State(
                "check the seller secret, chain time and existing deposit before funding",
            ));
        }
        Ok(wallet.fund_contract(&commitment, self.terms.qbq_qubits, rate)?)
    }

    /// Build a wallet PSQT with a fixed local destination. It can be signed
    /// and stored in advance. Finalization and relay always require the
    /// native consensus dry run to pass at the current chain tip.
    pub fn plan_qbq_claim(
        &self,
        wallet: &mut Wallet,
        view: &impl ChainView,
        ids: &Deposits,
        rate: u64,
    ) -> Result<Plan> {
        self.ensure_role(wallet, self.buyer_qbq)?;
        let (leg, secret) = self.btc_leg(view, ids.btc_point()?)?;
        let point = ids.qbq_point()?;
        if leg != Leg::Claimed || self.qbq_leg(view, point)? != Leg::Locked {
            return Err(Error::State(
                "waiting for a confirmed BTC claim and locked QBQ",
            ));
        }
        let secret = secret.ok_or(Error::State("missing Bitcoin claim preimage"))?;
        wallet.add_preimage(&secret);
        self.plan_spend(wallet, point, self.claim, self.buyer_qbq, rate)
    }

    /// Prebuild a refund without depending on Bitcoin node availability.
    /// The caller must check progress again before relay. A buyer who
    /// misses the grace period is exposed to the on-chain refund race.
    pub fn plan_qbq_refund(&self, wallet: &mut Wallet, point: OutPoint, rate: u64) -> Result<Plan> {
        self.ensure_role(wallet, self.seller_qbq)?;
        self.plan_spend(wallet, point, self.refund, self.seller_qbq, rate)
    }

    fn plan_spend(
        &self,
        wallet: &mut Wallet,
        point: OutPoint,
        branch: u8,
        key: Hash32,
        rate: u64,
    ) -> Result<Plan> {
        if !wallet
            .contract_outputs(&self.qbq_policy.commitment())
            .iter()
            .any(|o| o.outpoint == point && o.output == self.expected_qbq() && !o.reward)
        {
            return Err(Error::Funding("local QBQ wallet"));
        }
        let dest = Policy::single(key)
            .map_err(|_| Error::Spend("QBQ destination"))?
            .commitment();
        Ok(wallet.plan_contract_spend(&point, branch, dest, rate)?)
    }

    /// Signing produces a transaction that *reveals the secret*. Never
    /// distribute a draft or reveal it in logs. Recheck before broadcast.
    pub fn claim_btc(
        &self,
        view: &impl ChainView,
        ids: &Deposits,
        key: &SecretKey,
        wallet: &Wallet,
        rate: FeeRate,
    ) -> Result<BtcTx> {
        let dest = bitcoin::Address::p2wpkh(&self.seller_btc, bitcoin::Network::Regtest);
        self.claim_btc_to(view, ids, key, wallet, rate, &dest)
    }

    /// As `claim_btc`, paying to a verified local Bitcoin Core address.
    pub fn claim_btc_to(
        &self,
        view: &impl ChainView,
        ids: &Deposits,
        key: &SecretKey,
        wallet: &Wallet,
        rate: FeeRate,
        destination: &bitcoin::Address,
    ) -> Result<BtcTx> {
        self.ensure_role(wallet, self.seller_qbq)?;
        if !self.progress(view, ids)?.can_claim_btc {
            return Err(Error::State(
                "the BTC reveal window is closed or deposits are unconfirmed",
            ));
        }
        let secret = wallet
            .preimage(&self.hashlock)
            .ok_or(Error::State("seller secret unavailable"))?;
        self.sign_btc(
            ids.btc_point()?,
            key,
            Some(&secret),
            rate,
            destination,
            LockTime::ZERO,
        )
    }

    /// Independent of the other chain. Can be signed in advance. The
    /// output amount and script are bound by the BIP143 signature and
    /// nLockTime enforces the refund deadline even if the listing vanished.
    pub fn refund_btc(&self, point: BtcPoint, key: &SecretKey, rate: FeeRate) -> Result<BtcTx> {
        let dest = bitcoin::Address::p2wpkh(&self.buyer_btc, bitcoin::Network::Regtest);
        self.refund_btc_to(point, key, rate, &dest)
    }

    /// As `refund_btc`, paying to a verified local Bitcoin Core address.
    pub fn refund_btc_to(
        &self,
        point: BtcPoint,
        key: &SecretKey,
        rate: FeeRate,
        destination: &bitcoin::Address,
    ) -> Result<BtcTx> {
        self.sign_btc(point, key, None, rate, destination, LockTime::ZERO)
    }

    pub(super) fn sign_btc(
        &self,
        point: BtcPoint,
        key: &SecretKey,
        secret: Option<&Hash32>,
        rate: FeeRate,
        destination: &bitcoin::Address,
        claim_lock: LockTime,
    ) -> Result<BtcTx> {
        let secp = Secp256k1::signing_only();
        let pk = if secret.is_some() {
            self.seller_btc
        } else {
            self.buyer_btc
        };
        if point.is_null() || CompressedPublicKey(key.public_key(&secp)) != pk {
            return Err(Error::Spend("invalid Bitcoin outpoint or key"));
        }
        if secret.is_some_and(|s| sha256(s) != self.hashlock) {
            return Err(Error::Spend("the secret does not match"));
        }

        let make_witness = |sig: &[u8]| {
            let mut w = Witness::new();
            w.push(sig);
            if let Some(s) = secret {
                w.push(s);
                w.push([1]);
            } else {
                w.push([]);
            }
            w.push(self.btc_script.as_bytes());
            w
        };
        let payout = destination.script_pubkey();
        if !destination
            .as_unchecked()
            .is_valid_for_network(bitcoin::Network::Regtest)
            || !payout.is_p2wpkh()
        {
            return Err(Error::Spend("expected a local regtest P2WPKH payout"));
        }
        let mut tx = BtcTx {
            version: bitcoin::transaction::Version::TWO,
            lock_time: if secret.is_some() {
                claim_lock
            } else {
                self.btc_lock
            },
            input: vec![TxIn {
                previous_output: point,
                sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
                script_sig: ScriptBuf::new(),
                witness: make_witness(&[0; 73]),
            }],
            output: vec![BtcOutput {
                value: Amount::ZERO,
                script_pubkey: payout,
            }],
        };
        let prev = self.expected_btc().value;
        let fee = rate
            .fee_vb(tx.vsize() as u64)
            .filter(|f| *f > Amount::ZERO && f.to_sat() <= prev.to_sat() / 4)
            .ok_or(Error::Spend("Bitcoin fee must be positive and at most 25%"))?;
        tx.output[0].value = prev
            .checked_sub(fee)
            .filter(|v| *v >= tx.output[0].script_pubkey.minimal_non_dust())
            .ok_or(Error::Spend("Bitcoin payout would be dust"))?;
        let sighash_type = EcdsaSighashType::All;
        let hash = SighashCache::new(&tx)
            .p2wsh_signature_hash(0, &self.btc_script, prev, sighash_type)
            .map_err(|_| Error::Spend("Bitcoin signature hash failed"))?;
        let signature = secp.sign_ecdsa(&Message::from_digest(hash.to_byte_array()), key);
        let sig = bitcoin::ecdsa::Signature {
            signature,
            sighash_type,
        };
        tx.input[0].witness = make_witness(&sig.to_vec());
        Ok(tx)
    }
}
