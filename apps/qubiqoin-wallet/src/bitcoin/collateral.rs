//! Native SegWit V2 collateral. The only spending path after CLTV is the
//! same wallet's key. Prepare both signatures and verify their exact effects
//! before the caller durably saves this pair and submits the parent.
//! This lock does not pay the seller or implement atomic settlement.
use super::*;
use qubiqoin_swap::bitcoin::{
    BlockHash,
    opcodes::all::{OP_CHECKSIG, OP_CLTV, OP_DROP},
    script::Builder,
};
use serde::Serialize;

// Recovery format: changing version-1 rates, selection or fee policy must
// preserve validation of already sealed pairs. A fixed rate keeps Max, the
// reviewed parent and the pre-signed child in sync. A busy network can
// delay either transaction. Never silently reprice.
pub(crate) const RATE: u64 = 2;
const MIN_LOCK: u64 = 2_000;
const MAX_HOLD: u64 = qubiqoin_wallet_core::market::LIFETIME + 2 * 86_400;
const BAD: &str = "Bitcoin lock or return transaction does not match the reviewed details.";
const INVALID_TIME: &str = "Check the Bitcoin return time and review again.";
const FEES: &str = "Funding and return fees would exceed the Bitcoin safety limit.";
const PROVIDER_ERROR: &str = "Cannot verify the Bitcoin transaction status. Retry later.";

// A one-input, one-output P2WPKH return is 82 bytes before witness.
// Marker + flag, item count, length prefixes, 73-byte DER+sighash and
// <=43-byte CLTV script add <=121 weight units. Round vsize up.
pub(crate) const RETURN_FEE: u64 = (82 + 121_u64.div_ceil(4)) * RATE;

fn check_fees(sats: u64, fee: u64) -> Result<()> {
    ensure!(
        (MIN_LOCK..=MAX_SATS).contains(&sats),
        "Enter at least 0.00002000 BTC."
    );
    ensure!(
        fee <= MAX_FEE && fee + RETURN_FEE <= sats / 4 && sats >= MIN_OUTPUT + RETURN_FEE,
        FEES
    );
    Ok(())
}

/// Largest exact amount permitted by the same selection and safety policy as
/// Plan::prepare. Exclude an unaffordable extra input rather than losing the
/// last usable prefix. The return fee comes out of the locked output once.
pub(super) fn maximum(mut coins: Vec<Coin>) -> Result<u64> {
    Payment::spendable(&mut coins, RATE)?;
    let mut total = 0;
    let mut best = 0;
    for (index, coin) in coins.iter().enumerate() {
        total += coin.value;
        let fee = Payment::no_change_fee(index + 1, 34, RATE);
        let sats = total.saturating_sub(fee);
        if check_fees(sats, fee).is_ok() {
            best = sats;
        }
    }
    Ok(best)
}

fn witness(owner: &str, unlock: u64) -> Result<(CompressedPublicKey, ScriptBuf)> {
    ensure!(
        (500_000_000..=4_102_444_800).contains(&unlock),
        INVALID_TIME
    );
    let key: CompressedPublicKey = owner.parse().context(BAD)?;
    ensure!(key.to_string() == owner, BAD);
    let script = Builder::new()
        .push_int(unlock as i64)
        .push_opcode(OP_CLTV)
        .push_opcode(OP_DROP)
        .push_slice(key.to_bytes())
        .push_opcode(OP_CHECKSIG)
        .into_script();
    Ok((key, script))
}

fn check_time(unlock: u64, now: u64) -> Result<()> {
    ensure!(
        (600..=MAX_HOLD).contains(&unlock.saturating_sub(now)),
        INVALID_TIME
    );
    Ok(())
}

pub(crate) struct Plan {
    payment: Payment,
    owner: String,
    unlock: u64,
}

impl Plan {
    pub(crate) fn prepare(
        owner: &str,
        sats: u64,
        unlock: u64,
        reserved: &HashSet<OutPoint>,
    ) -> Result<Self> {
        check_time(unlock, qubiqoin_core::now())?;
        let (key, _) = witness(owner, unlock)?;
        let source = Address::p2wpkh(&key, Network::Bitcoin);
        let light = Light::new()?;
        let mut coins = light.coins(&source)?;
        coins.retain(|coin| !reserved.contains(&coin.prev()));
        let plan = Self::build(owner, sats, unlock, coins)?;
        light.check_inputs(&plan.payment)?;
        Ok(plan)
    }

    // Also reconstructs signed records after maturity. In particular, do
    // not impose the *creation* time window on an old return transaction.
    fn build(owner: &str, sats: u64, unlock: u64, coins: Vec<Coin>) -> Result<Self> {
        let (key, script) = witness(owner, unlock)?;
        let payment = Payment::build(
            Address::p2wpkh(&key, Network::Bitcoin),
            Address::p2wsh(&script, Network::Bitcoin),
            sats,
            RATE,
            coins,
        )?;
        check_fees(sats, payment.fee)?;
        Ok(Self {
            owner: owner.to_owned(),
            payment,
            unlock,
        })
    }

    pub(crate) fn inputs(&self) -> Vec<OutPoint> {
        self.payment.coins.iter().map(Coin::prev).collect()
    }

    pub(crate) fn review(&self) -> Value {
        let mut info = self.payment.review("");
        if let Some(object) = info.as_object_mut() {
            object.remove("review");
        }
        info["vout"] = json!(0);
        info["unlock"] = json!(self.unlock);
        info["refund_fee"] = json!(RETURN_FEE);
        info["refund_sats"] = json!(self.payment.tx.output[0].value.to_sat() - RETURN_FEE);
        info
    }

    fn unsigned_return(&self) -> Result<Transaction> {
        let output = &self.payment.tx.output[0];
        Ok(Transaction {
            version: Version::TWO,
            lock_time: LockTime::from_time(u32::try_from(self.unlock)?)?,
            input: vec![TxIn {
                previous_output: OutPoint::new(self.payment.tx.compute_txid(), 0),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
                witness: Witness::new(),
            }],
            output: vec![TxOut {
                value: Amount::from_sat(output.value.to_sat() - RETURN_FEE),
                script_pubkey: self.payment.source.script_pubkey(),
            }],
        })
    }

    // The caller must hold bitcoin_gate from the reservation check through
    // the durable write, and bind this immutable plan to the original unlock.
    pub(crate) fn sign(self, words: RecoveryPhrase) -> Result<Pair> {
        let light = Light::new()?;
        let coins = light.coins(&self.payment.source)?;
        self.require_inputs(&coins)?;
        light.check_inputs(&self.payment)?;
        check_time(self.unlock, qubiqoin_core::now())?;
        self.sign_local(&LocalKey::derive(words)?)
    }

    fn require_inputs(&self, current: &[Coin]) -> Result<()> {
        totals(current)?;
        ensure!(
            self.payment.coins.iter().all(|prior| current
                .iter()
                .any(|coin| prior.prev() == coin.prev()
                    && coin.value == prior.value
                    && coin.status.confirmed)),
            "Bitcoin inputs changed. Check your balance and review again."
        );
        Ok(())
    }

    fn sign_local(self, key: &LocalKey) -> Result<Pair> {
        ensure!(key.address(Network::Bitcoin) == self.payment.source, BAD);
        let txid = self.payment.tx.compute_txid().to_string();
        let sats = self.payment.tx.output[0].value;
        let values = self.payment.coins.iter().map(|c| c.value).collect();
        let (_, script) = witness(&self.owner, self.unlock)?;
        let mut refund = self.unsigned_return()?;
        let hash = SighashCache::new(&refund).p2wsh_signature_hash(
            0,
            &script,
            sats,
            EcdsaSighashType::All,
        )?;
        let sig = ecdsa::Signature::sighash_all(
            Secp256k1::new().sign_ecdsa(&Message::from(hash), &key.0),
        );
        refund.input[0].witness.push(sig.serialize());
        refund.input[0].witness.push(script.as_bytes());
        let signed = self.payment.sign(key, Network::Bitcoin)?;
        let pair = Pair {
            owner: self.owner,
            unlock: self.unlock,
            values,
            funding: serialize_hex(&signed),
            refund: serialize_hex(&refund),
        };
        pair.validate(&pair.owner, sats.to_sat(), pair.unlock, &txid)?;
        Ok(pair)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pair {
    owner: String,
    unlock: u64,
    // Prevout amounts are committed by each BIP143 signature. Keep these
    // for independent validation after a restart without network or keys.
    values: Vec<u64>,
    funding: String,
    pub(crate) refund: String,
}

fn decode(raw: &str) -> Result<Transaction> {
    ensure!(raw.len() <= 4096, BAD);
    let tx: Transaction = deserialize(&hex::decode(raw)?)?;
    ensure!(serialize_hex(&tx) == raw, BAD);
    Ok(tx)
}

fn verify(w: &Witness, message: Message, expected: &[u8], key: &CompressedPublicKey) -> Result<()> {
    let mut stack = w.iter();
    let raw = stack.next().context(BAD)?;
    let sig = ecdsa::Signature::from_slice(raw)?;
    ensure!(
        sig.sighash_type == EcdsaSighashType::All
            && sig.to_vec() == raw
            && stack.next() == Some(expected)
            && stack.next().is_none(),
        BAD
    );
    Secp256k1::verification_only().verify_ecdsa(&message, &sig.signature, &key.0)?;
    Ok(())
}

impl Pair {
    /// Recovery kits must never include the authority to submit a payment.
    /// Native SegWit signatures can be removed without changing the txid.
    /// The return continues to bind that exact transaction and output.
    pub(crate) fn strip_funding_signature(&mut self) -> Result<()> {
        let (mut parent, _, _) = self.checked()?;
        for input in &mut parent.input {
            input.witness = Witness::new();
        }
        self.funding = serialize_hex(&parent);
        Ok(())
    }

    pub(crate) fn has_funding_signature(&self) -> Result<bool> {
        let (parent, _, _) = self.checked()?;
        Ok(Self::signed(&parent))
    }

    fn signed(parent: &Transaction) -> bool {
        !parent.input.is_empty() && parent.input.iter().all(|i| !i.witness.is_empty())
    }

    pub(crate) fn inputs(&self) -> Result<Vec<OutPoint>> {
        Ok(decode(&self.funding)?
            .input
            .iter()
            .map(|i| i.previous_output)
            .collect())
    }

    pub(crate) fn refund_txid(&self) -> Result<String> {
        Ok(decode(&self.refund)?.compute_txid().to_string())
    }

    #[cfg(test)]
    pub(crate) fn funding_txid(&self) -> Result<String> {
        Ok(decode(&self.funding)?.compute_txid().to_string())
    }

    pub(crate) fn validate(&self, owner: &str, sats: u64, unlock: u64, txid: &str) -> Result<()> {
        ensure!(owner == self.owner && unlock == self.unlock, BAD);
        let (funding, _, _) = self.checked()?;
        ensure!(
            funding.compute_txid().to_string() == txid && funding.output[0].value.to_sat() == sats,
            BAD
        );
        Ok(())
    }

    fn checked(&self) -> Result<(Transaction, Transaction, Plan)> {
        let funding = decode(&self.funding)?;
        let refund = decode(&self.refund)?;
        let (key, script) = witness(&self.owner, self.unlock)?;
        let amount = funding.output.first().context(BAD)?.value;
        ensure!(
            (1..=MAX_INPUTS).contains(&self.values.len())
                && funding.input.len() == self.values.len(),
            BAD
        );
        let coins = funding
            .input
            .iter()
            .zip(&self.values)
            .map(|(input, &value)| Coin {
                txid: input.previous_output.txid,
                vout: input.previous_output.vout,
                value,
                status: Status { confirmed: true },
            })
            .collect();
        let plan = Plan::build(&self.owner, amount.to_sat(), self.unlock, coins)?;
        // SegWit txids commit to all non-witness fields. An exported kit
        // has no parent witnesses. Otherwise check every signature, input
        // value and exact script. A partially signed record is never valid.
        ensure!(
            funding.compute_txid() == plan.payment.tx.compute_txid()
                && refund.compute_txid() == plan.unsigned_return()?.compute_txid()
                && funding.vsize() as u64 * RATE <= plan.payment.fee
                && refund.vsize() as u64 * RATE <= RETURN_FEE,
            BAD
        );
        if funding.input.iter().any(|input| !input.witness.is_empty()) {
            let mut cache = SighashCache::new(&funding);
            for (index, input) in funding.input.iter().enumerate() {
                let hash = cache.p2wpkh_signature_hash(
                    index,
                    &plan.payment.source.script_pubkey(),
                    Amount::from_sat(self.values[index]),
                    EcdsaSighashType::All,
                )?;
                verify(&input.witness, Message::from(hash), &key.to_bytes(), &key)?;
            }
        }
        let hash = SighashCache::new(&refund).p2wsh_signature_hash(
            0,
            &script,
            amount,
            EcdsaSighashType::All,
        )?;
        verify(
            &refund.input[0].witness,
            Message::from(hash),
            script.as_bytes(),
            &key,
        )?;
        Ok((funding, refund, plan))
    }

    /// Final availability check after the user has saved the return packet.
    /// The caller still needs to exclude any other local reservations.
    pub(crate) fn check_inputs(&self) -> Result<()> {
        let (parent, _, plan) = self.checked()?;
        ensure!(Self::signed(&parent), BAD);
        let light = Light::new()?;
        plan.require_inputs(&light.coins(&plan.payment.source)?)?;
        light.check_inputs(&plan.payment)?;
        check_time(self.unlock, qubiqoin_core::now())
    }

    pub(crate) fn broadcast_funding(&self) -> Result<bool> {
        let (tx, _, _) = self.checked()?;
        ensure!(Self::signed(&tx), BAD);
        check_time(self.unlock, qubiqoin_core::now())?;
        broadcast(&Light::new()?, &tx)
    }

    pub(crate) fn broadcast_refund(&self) -> Result<bool> {
        let (_, tx, _) = self.checked()?;
        let client = Light::new()?;
        let block = tip(&client)?;
        ensure!(
            block.mediantime > self.unlock,
            "Waiting for Bitcoin median time."
        );
        broadcast(&client, &tx)
    }

    /// Provider observation for progress only. Never authorize a list or
    /// payment from this result. The relay makes its own admission decision.
    pub(crate) fn confirmations(&self, refund: bool) -> Result<u64> {
        let (parent, child, _) = self.checked()?;
        let txid = if refund { child } else { parent }.compute_txid();
        let client = Light::new()?;
        let state: TxState =
            serde_json::from_slice(&client.request(&format!("tx/{txid}/status"), None, 4096)?)?;
        if !state.confirmed {
            return Ok(0);
        }
        let height = state.block_height.context(PROVIDER_ERROR)?;
        let hash = state.block_hash.context(PROVIDER_ERROR)?;
        ensure!(
            block_hash(&client, &format!("block-height/{height}"))? == hash,
            PROVIDER_ERROR
        );
        let block = tip(&client)?;
        ensure!(height > 0 && height <= block.height, PROVIDER_ERROR);
        Ok(block.height - height + 1)
    }
}

fn broadcast(client: &Light, tx: &Transaction) -> Result<bool> {
    let reply = client.request("tx", Some(serialize_hex(tx)), 256)?;
    Ok(std::str::from_utf8(&reply)?.trim() == tx.compute_txid().to_string())
}

#[derive(Deserialize)]
struct TxState {
    confirmed: bool,
    block_height: Option<u64>,
    block_hash: Option<String>,
}

#[derive(Deserialize)]
struct Block {
    id: String,
    height: u64,
    mediantime: u64,
}

fn block_hash(client: &Light, path: &str) -> Result<String> {
    let response = client.request(path, None, 128)?;
    let hash = std::str::from_utf8(&response)?
        .trim()
        .parse::<BlockHash>()?;
    Ok(hash.to_string())
}

fn tip(client: &Light) -> Result<Block> {
    let hash = block_hash(client, "blocks/tip/hash")?;
    let block: Block =
        serde_json::from_slice(&client.request(&format!("block/{hash}"), None, 8192)?)?;
    ensure!(
        block.id == hash
            && block.height <= u64::from(u32::MAX)
            && block.mediantime.abs_diff(qubiqoin_core::now()) <= 6 * 3600,
        PROVIDER_ERROR
    );
    Ok(block)
}

#[cfg(test)]
pub(crate) fn test_pair(words: RecoveryPhrase, unlock: u64) -> Pair {
    let key = LocalKey::derive(words).unwrap();
    let owner = key.0.public_key(&Secp256k1::new()).to_string();
    let coin = Coin {
        txid: "a1".repeat(32).parse().unwrap(),
        vout: 0,
        value: 100_000,
        status: Status { confirmed: true },
    };
    Plan::build(&owner, 50_000, unlock, vec![coin])
        .unwrap()
        .sign_local(&key)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic inputs only. The script interpreter runs offline and never
    // submits either signed transaction to any network or starts a miner.
    const WHEN: u64 = 1_800_000_000;
    fn fixture() -> (LocalKey, String) {
        let key = LocalKey::derive(RecoveryPhrase::from_entropy(&[23; 48])).unwrap();
        let owner = key.0.public_key(&Secp256k1::new()).to_string();
        (key, owner)
    }

    fn coin(id: u8, value: u64) -> Coin {
        Coin {
            txid: hex::encode([id; 32]).parse().unwrap(),
            vout: 1,
            value,
            status: Status { confirmed: true },
        }
    }

    fn pending(id: u8, value: u64) -> Coin {
        Coin {
            status: Status { confirmed: false },
            ..coin(id, value)
        }
    }

    #[test]
    fn maximum_deducts_funding_fee_once_and_obeys_all_input_limits() {
        let (key, owner) = fixture();
        let coins = vec![coin(1, 100_000), pending(2, 50_000), coin(3, 138)];
        let max = maximum(coins.clone()).unwrap();
        assert_eq!(max, 99_754);
        assert!(Plan::build(&owner, max + 1, WHEN, coins.clone()).is_err());
        let plan = Plan::build(&owner, max, WHEN, coins).unwrap();
        assert_eq!(plan.review()["fee"], 246);
        assert_eq!(plan.review()["refund_fee"], 226);
        assert_eq!(plan.review()["refund_sats"], 99_528);
        assert_eq!(plan.review()["change"], 0);
        assert_eq!(plan.inputs(), vec![coin(1, 100_000).prev()]);
        plan.sign_local(&key).unwrap();
        assert_eq!(maximum(vec![pending(1, 1_000_000)]).unwrap(), 0);
        assert_eq!(maximum(vec![coin(1, 2245)]).unwrap(), 0);
        assert_eq!(
            maximum(vec![coin(1, 2246), coin(2, 140)]).unwrap(),
            MIN_LOCK
        );
        assert!(maximum(vec![coin(1, 10_000), coin(1, 20_000)]).is_err());
        assert!(maximum(vec![coin(1, u64::MAX)]).is_err());
        let many: Vec<_> = (1..=9).map(|i| coin(i, 10_000)).collect();
        let max = maximum(many.clone()).unwrap();
        assert_eq!(max, 80_000 - (54 + 69 * 8) * RATE);
        assert!(Plan::build(&owner, max + 1, WHEN, many.clone()).is_err());
        let plan = Plan::build(&owner, max, WHEN, many).unwrap();
        assert_eq!(plan.inputs().len(), MAX_INPUTS);
        let (tx, _, _) = plan.sign_local(&key).unwrap().checked().unwrap();
        assert_eq!(tx.input.len(), MAX_INPUTS);
        assert_eq!(tx.output.len(), 1);
    }

    #[test]
    fn both_signatures_verify_in_consensus_interpreter_and_close_the_loop() {
        let (key, owner) = fixture();
        let source = key.address(Network::Bitcoin);
        let coins = vec![coin(1, 35_000), coin(2, 25_000)];
        for unlock in [WHEN, 2_147_483_648, 4_102_444_800] {
            let plan = Plan::build(&owner, 50_000, unlock, coins.clone()).unwrap();
            let review = plan.review();
            assert_eq!(review["refund_sats"], 49_774);
            assert_eq!(review["fee"], (54 + 69 * 2 + 31) * RATE);
            assert_eq!(review["change"], 10_000 - review["fee"].as_u64().unwrap());
            let pair = plan.sign_local(&key).unwrap();
            let serialized = serde_json::to_vec(&pair).unwrap();
            let restored: Pair = serde_json::from_slice(&serialized).unwrap();
            let (fund, refund, _) = restored.checked().unwrap();
            let txid = fund.compute_txid();
            restored
                .validate(&owner, 50_000, unlock, &txid.to_string())
                .unwrap();
            assert_eq!(review["txid"], txid.to_string());
            assert_eq!(review["vout"], 0);
            assert_eq!(
                restored.refund_txid().unwrap(),
                refund.compute_txid().to_string()
            );
            assert_eq!(
                restored.inputs().unwrap(),
                coins.iter().map(Coin::prev).collect::<Vec<_>>()
            );
            fund.verify(|p| {
                coins.iter().find(|c| c.prev() == *p).map(|c| TxOut {
                    value: Amount::from_sat(c.value),
                    script_pubkey: source.script_pubkey(),
                })
            })
            .unwrap();
            let script = witness(&owner, unlock).unwrap().1;
            if unlock == WHEN {
                assert_eq!(
                    hex::encode(script.as_bytes()),
                    format!("0400d2496bb17521{owner}ac")
                );
            }
            assert_eq!(fund.output[0].script_pubkey, script.to_p2wsh());
            assert_eq!(fund.output[0].value.to_sat(), 50_000);
            assert_eq!(fund.output[1].script_pubkey, source.script_pubkey());
            assert_eq!(
                fund.output[1].value.to_sat(),
                review["change"].as_u64().unwrap()
            );
            let prev =
                |p: &OutPoint| (*p == OutPoint::new(txid, 0)).then(|| fund.output[0].clone());
            refund.verify(prev).unwrap();
            assert_eq!(refund.input.len(), 1);
            assert_eq!(refund.output.len(), 1);
            assert_eq!(refund.output[0].script_pubkey, source.script_pubkey());
            assert_eq!(refund.output[0].value.to_sat(), 49_774);
            assert_eq!(u64::from(refund.lock_time.to_consensus_u32()), unlock);
            assert_ne!(refund.input[0].sequence, Sequence::MAX);
            assert!(refund.vsize() as u64 * RATE <= RETURN_FEE);
            for (time, sequence) in [
                (unlock - 1, Sequence::ENABLE_RBF_NO_LOCKTIME),
                (unlock, Sequence::MAX),
            ] {
                // Re-sign to isolate the CLTV check from signature failures.
                let mut invalid = refund.clone();
                invalid.lock_time = LockTime::from_time(time as u32).unwrap();
                invalid.input[0].sequence = sequence;
                let hash = SighashCache::new(&invalid)
                    .p2wsh_signature_hash(0, &script, fund.output[0].value, EcdsaSighashType::All)
                    .unwrap();
                let sig = ecdsa::Signature::sighash_all(
                    Secp256k1::new().sign_ecdsa(&Message::from(hash), &key.0),
                );
                invalid.input[0].witness = Witness::from_slice(&[sig.to_vec(), script.to_bytes()]);
                assert!(invalid.verify(prev).is_err());
            }
        }
    }

    #[test]
    fn stale_inputs_bad_amounts_and_wrong_owner_stop_before_signing() {
        let (_, owner) = fixture();
        let good = coin(1, 100_000);
        let build = |sats| Plan::build(&owner, sats, WHEN, vec![good.clone()]);
        assert!(build(MIN_LOCK - 1).is_err());
        assert!(build(100_000).is_err());
        assert!(build(100_001).is_err());
        // Too much BTC would be donated to fees as sub-dust change.
        assert!(Plan::build(&owner, MIN_LOCK, WHEN, vec![coin(1, 2_500)]).is_err());
        let plan = build(50_000).unwrap();
        plan.require_inputs(&[good.clone(), pending(2, 2_000)])
            .unwrap();
        assert!(plan.require_inputs(&[]).is_err());
        assert!(plan.require_inputs(&[pending(1, 100_000)]).is_err());
        assert!(plan.require_inputs(&[coin(2, 100_000)]).is_err());
        assert!(plan.require_inputs(&[coin(1, 100_001)]).is_err());
        assert!(plan.require_inputs(&[good.clone(), good]).is_err());
        let other = LocalKey::derive(RecoveryPhrase::from_entropy(&[24; 48])).unwrap();
        assert!(plan.sign_local(&other).is_err());
        assert!(check_time(WHEN + 599, WHEN).is_err());
        assert!(check_time(WHEN, WHEN).is_err());
        assert!(check_time(WHEN + MAX_HOLD + 1, WHEN).is_err());
        check_time(WHEN + 600, WHEN).unwrap();
        check_time(WHEN + MAX_HOLD, WHEN).unwrap();
        assert!(witness(&owner, 499_999_999).is_err());
        assert!(witness(&owner, 4_102_444_801).is_err());
        assert!(witness(&owner.to_uppercase(), WHEN).is_err());
    }

    #[test]
    fn backup_can_return_but_cannot_submit_or_modify_the_parent() {
        let (key, owner) = fixture();
        let pair = Plan::build(&owner, 50_000, WHEN, vec![coin(1, 30_000), coin(2, 30_000)])
            .unwrap()
            .sign_local(&key)
            .unwrap();
        let (parent, child, _) = pair.checked().unwrap();
        assert!(pair.has_funding_signature().unwrap());
        let mut partial = pair.clone();
        let mut missing = parent.clone();
        missing.input[0].witness = Witness::new();
        partial.funding = serialize_hex(&missing);
        assert!(partial.checked().is_err());
        let mut kit = pair.clone();
        kit.strip_funding_signature().unwrap();
        let restored: Pair = serde_json::from_slice(&serde_json::to_vec(&kit).unwrap()).unwrap();
        assert!(pair.has_funding_signature().unwrap());
        assert!(!restored.has_funding_signature().unwrap());
        let (unsigned, returned, _) = restored.checked().unwrap();
        assert!(unsigned.input.iter().all(|i| i.witness.is_empty()));
        assert_eq!(unsigned.compute_txid(), parent.compute_txid());
        assert_eq!(returned, child);
        let mut tampered = unsigned;
        tampered.output[0].value = Amount::from_sat(42_000);
        kit.funding = serialize_hex(&tampered);
        assert!(kit.checked().is_err());
    }

    #[test]
    fn recovery_verifies_all_fields_and_witnesses_not_just_the_txids() {
        let (key, owner) = fixture();
        let pair = Plan::build(&owner, 50_000, WHEN, vec![coin(1, 100_000)])
            .unwrap()
            .sign_local(&key)
            .unwrap();
        let (fund, refund, _) = pair.checked().unwrap();
        let id = pair.funding_txid().unwrap();
        assert!(pair.validate(&owner, 50_001, WHEN, &id).is_err());
        assert!(pair.validate(&owner, 50_000, WHEN + 1, &id).is_err());
        assert!(
            pair.validate(&owner, 50_000, WHEN, &"ab".repeat(32))
                .is_err()
        );
        assert!(pair.validate("other", 50_000, WHEN, &id).is_err());
        for case in 0..11 {
            let mut bad = pair.clone();
            let mut parent = fund.clone();
            let mut back = refund.clone();
            match case {
                0 => bad.values[0] += 1,
                1 => bad.values.clear(),
                2 => bad.unlock += 1,
                3 => parent.input[0].witness.push([1u8]),
                4 => back.input[0].witness = Witness::new(),
                5 => back.input[0].witness.push([1u8]),
                6 => back.output[0].value = Amount::from_sat(50_000),
                7 => back.output[0].script_pubkey = ScriptBuf::new(),
                8 => parent.output[0].value = Amount::from_sat(1),
                9 => back.input[0].previous_output.vout = 1,
                _ => {
                    let mut signature = back.input[0].witness.to_vec();
                    signature[0][10] ^= 1;
                    back.input[0].witness = Witness::from_slice(&signature);
                }
            }
            bad.funding = serialize_hex(&parent);
            bad.refund = serialize_hex(&back);
            assert!(bad.checked().is_err(), "case {case}");
        }
        assert!(decode("00").is_err());
        assert!(decode(&"00".repeat(2049)).is_err());
    }
}
