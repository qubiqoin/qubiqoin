//! A buyer signs only a fixed payout and agreement commitment. A watcher
//! inserts the missing 32-byte witness after a confirmed Bitcoin disclosure.
//! It needs no wallet, seed, derivation hint or signing key.

use super::{Trade, View};
use crate::{Deposits, Error, Leg, Observation, Result};
use bitcoin::{
    FeeRate, Transaction as BitcoinTx, TxOut as BitcoinOutput, ecdsa,
    hashes::Hash,
    secp256k1::{Message, Secp256k1, SecretKey},
    sighash::SighashCache,
};
use qubiqoin_core::{
    OutPoint, Transaction, TxOut, consensus::TxContext, policy::Policy, tx::TX_VERSION,
};
use qubiqoin_crypto::hash::tagged_parts;
use qubiqoin_wallet_core::{
    Psqt, SignOptions, Wallet,
    psqt::{PsqtInput, PsqtOutput, SignerState},
    send::{dust_threshold, fee_for},
};
use serde::{Deserialize, Deserializer, Serialize};

const FORMAT: u8 = 1;
const MIN_RATE: u64 = 1_000;
// One PQ-DUAL-v1 authorization, one contract input, two fixed outputs.
const MAX_BASE64: usize = 52_000;

/// Persist as part of the agreement before paying. Parsing an envelope
/// does not establish validity. Verify against locally reconstructed terms.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BuyerClaim {
    version: u8,
    fee_rate: u64,
    #[serde(deserialize_with = "bounded")]
    psqt: String,
}

fn bounded<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    let text = String::deserialize(d)?;
    if text.is_empty() || text.len() > MAX_BASE64 {
        return Err(serde::de::Error::custom("invalid buyer claim length"));
    }
    Ok(text)
}

impl Trade {
    /// Offline reconstruction only. A canonical zero height replaces
    /// unsigned PSQT metadata. Signing and completion restore a verified
    /// height. Neither chain needs to be online to check an existing proof.
    pub fn claim_plan(&self, point: OutPoint, rate: u64) -> Result<Psqt> {
        if point != self.expected_rollover() {
            return Err(Error::Funding("unexpected V3 rollover"));
        }
        let c = self.bitcoin(point)?;
        // The Bitcoin script already commits to the network pair, prices,
        // prelock, rollover and parties. Include its digest and the rate in
        // a signed DATA output so even a rewrapped PSQT cannot change them.
        let tag = tagged_parts(
            "Qubiqoin/swap/v3/buyer-claim/v1",
            &[c.btc_script.as_bytes(), &rate.to_le_bytes()],
        );
        let buyer = Policy::single(c.buyer_qbq)
            .map_err(|_| Error::Terms("invalid buyer payout key"))?
            .commitment();
        let input = PsqtInput::new(c.expected_qbq(), 0, false, c.qbq_policy.encode(), c.claim);
        let build = |value| {
            Psqt::create(
                self.hold.pair.qbq().params().domain(),
                Transaction {
                    version: TX_VERSION,
                    inputs: vec![point],
                    outputs: vec![
                        TxOut::Pay {
                            value,
                            commitment: buyer,
                        },
                        TxOut::Data {
                            payload: tag.to_vec(),
                        },
                    ],
                    witnesses: vec![],
                },
                vec![input.clone()],
                vec![PsqtOutput::default(); 2],
            )
        };
        let size = build(c.terms.qbq_qubits)?
            .final_size()
            .ok_or(Error::Spend("unknown claim size"))?;
        let fee = fee_for(size, rate);
        if rate < MIN_RATE
            || fee > c.terms.qbq_qubits / 4
            || c.terms.qbq_qubits - fee < dust_threshold(rate)
        {
            return Err(Error::Spend("invalid buyer claim fee or dust payout"));
        }
        Ok(build(c.terms.qbq_qubits - fee)?)
    }

    fn checked_claim(&self, point: OutPoint, claim: &BuyerClaim) -> Result<Psqt> {
        if claim.version != FORMAT || claim.psqt.len() > MAX_BASE64 {
            return Err(Error::Terms("unsupported V3 claim envelope"));
        }
        let mut expected = self.claim_plan(point, claim.fee_rate)?;
        let signed = Psqt::from_base64(&claim.psqt)?;
        let [input] = signed.inputs.as_slice() else {
            return Err(Error::Spend("expected one claim input"));
        };
        if input.auths.len() != 1 || input.auths[0].sighash_flag != expected.inputs[0].sighash {
            return Err(Error::Spend("missing full buyer authorization"));
        }
        expected.inputs[0].auths.clone_from(&input.auths);
        // Equality covers every byte, including destination, rate, policy,
        // unsigned hints, absent preimage and both signature components.
        if expected.to_base64() != claim.psqt
            || signed.signer_states(0)? != [(0, SignerState::Complete)]
        {
            return Err(Error::Spend("invalid buyer claim or wrong V3 agreement"));
        }
        Ok(signed)
    }

    /// Verify exact SIGHASH_ALL payout and both post-quantum components.
    /// This alone cannot establish that a deposit is still spendable.
    pub fn verify_claim(&self, point: OutPoint, claim: &BuyerClaim) -> Result<()> {
        self.checked_claim(point, claim).map(|_| ())
    }

    /// Sign before the buyer releases BTC. No preimage is needed or
    /// exported. A buyer who already knows it cannot create a fresh sale.
    pub fn presign_claim(
        &self,
        buyer: &mut Wallet,
        view: &impl View,
        point: OutPoint,
        rate: u64,
    ) -> Result<BuyerClaim> {
        self.window(view, self.schedule.fund_btc_before)?;
        self.check_rollover(view, point)?;
        let c = &self.contract;
        c.ensure_role(buyer, c.buyer_qbq)?;
        if buyer.knows_preimage(&c.hashlock)
            || !buyer
                .contracts()
                .iter()
                .any(|r| r.commitment == c.qbq_policy.commitment() && r.backup_confirmed)
            || !view
                .bitcoin_deposits(&self.bitcoin(point)?.expected_btc())?
                .is_empty()
        {
            return Err(Error::State(
                "buyer claim requires fresh secret, backup and no BTC funding",
            ));
        }
        let mut psqt = self.claim_plan(point, rate)?;
        let payout = psqt.tx.outputs[0].value();
        if c.terms.qbq_qubits - payout > buyer.settings().fee_ceiling
            || payout < buyer.dust_threshold(rate)
        {
            return Err(Error::Spend("buyer claim exceeds local fee or dust limits"));
        }
        let height = buyer
            .contract_outputs(&c.qbq_policy.commitment())
            .into_iter()
            .find(|o| o.outpoint == point && o.output == c.expected_qbq() && !o.reward)
            .ok_or(Error::Funding(
                "sync the exact QBQ sale output before signing",
            ))?
            .height;
        psqt.inputs[0].spent_height = height;
        buyer.sign_psqt(&mut psqt, &SignOptions::default())?;
        psqt.inputs[0].spent_height = 0;
        let claim = BuyerClaim {
            version: FORMAT,
            fee_rate: rate,
            psqt: psqt.to_base64(),
        };
        self.verify_claim(point, &claim)?;
        Ok(claim)
    }

    pub fn protected_bitcoin_deposit(
        &self,
        buyer: &Wallet,
        view: &impl View,
        point: OutPoint,
        refund_key: &SecretKey,
        claim: &BuyerClaim,
    ) -> Result<BitcoinOutput> {
        self.hold.pair.require_lab()?;
        self.verify_claim(point, claim)?;
        self.deposit_output(buyer, view, point, refund_key)
    }

    pub fn protected_claim_btc(
        &self,
        seller: &Wallet,
        view: &impl View,
        ids: &Deposits,
        key: &SecretKey,
        rate: FeeRate,
        claim: &BuyerClaim,
    ) -> Result<BitcoinTx> {
        self.hold.pair.require_lab()?;
        self.verify_claim(ids.qbq_point()?, claim)?;
        self.reveal(seller, view, ids, key, rate)
    }

    /// Complete the buyer's payout without a wallet. The view must come
    /// from validated chain data. A witness pasted by a remote party is
    /// never evidence of inclusion or depth. A late buyer can still race
    /// the refund for a confirmed, unspent sale output.
    pub fn complete_claim(
        &self,
        view: &impl View,
        ids: &Deposits,
        claim: &BuyerClaim,
    ) -> Result<Transaction> {
        let mtp = self.hold.pair.local_qbq(view)?;
        self.hold.pair.local_btc(view)?;
        let point = ids.qbq_point()?;
        self.check_rollover(view, point)?;
        let mut psqt = self.checked_claim(point, claim)?;
        let c = self.bitcoin(point)?;
        let btc = ids.btc_point()?;
        let (leg, secret) = c.btc_leg(view, btc)?;
        if leg != Leg::Claimed {
            return Err(Error::State("wait for the confirmed seller BTC claim"));
        }
        let secret = secret.ok_or(Error::State("missing BTC claim preimage"))?;
        // Check the actual seller signature in addition to ChainView's
        // confirmation and witness checks. A forged stack alone is useless.
        let Observation::Spent { spend, .. } = view.btc(btc)? else {
            return Err(Error::State("lost Bitcoin spend"));
        };
        let (index, input) = spend
            .input
            .iter()
            .enumerate()
            .find(|(_, i)| i.previous_output == btc)
            .ok_or(Error::State("missing Bitcoin claim input"))?;
        if input.witness.nth(1) != Some(secret.as_slice())
            || input.witness.last() != Some(c.btc_script.as_bytes())
            || !input.enables_lock_time()
            || !spend.lock_time.is_block_time()
            || spend.lock_time.to_consensus_u32() < self.open_lock()?.to_consensus_u32()
        {
            return Err(Error::State("invalid seller BTC claim witness or time"));
        }
        let invalid = || Error::State("invalid Bitcoin claim signature");
        let sig = ecdsa::Signature::from_slice(input.witness.nth(0).ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        let hash = SighashCache::new(&spend)
            .p2wsh_signature_hash(
                index,
                &c.btc_script,
                c.expected_btc().value,
                sig.sighash_type,
            )
            .map_err(|_| invalid())?;
        let mut normalized = sig.signature;
        normalized.normalize_s();
        Secp256k1::verification_only()
            .verify_ecdsa(
                &Message::from_digest(hash.to_byte_array()),
                &normalized,
                &c.seller_btc.0,
            )
            .map_err(|_| invalid())?;

        let Observation::Unspent {
            output,
            confirmations,
        } = view.qbq(point)?
        else {
            return Err(Error::Funding("QBQ output is unavailable"));
        };
        let next = view
            .qbq_height()?
            .checked_add(1)
            .ok_or(Error::State("invalid QBQ height"))?;
        let height = next
            .checked_sub(u64::from(confirmations))
            .filter(|h| *h > 0)
            .ok_or(Error::State("invalid rollover depth"))?;
        if output != psqt.inputs[0].spent || confirmations < crate::MIN_QBQ_CONFIRMATIONS {
            return Err(Error::Funding("QBQ output changed"));
        }
        psqt.inputs[0].spent_height = height;
        psqt.set_preimage(0, *secret)?;
        let params = self.hold.pair.qbq().params();
        // The only input was just checked against the trusted snapshot.
        // The height above replaces the untrusted PSQT height. The dry run
        // also verifies the exact transaction and both signature algorithms.
        let verified = psqt.clone();
        psqt.finalize(&TxContext::new(&params, next, mtp), &verified.self_view())?;
        Ok(psqt.extract()?)
    }
}
