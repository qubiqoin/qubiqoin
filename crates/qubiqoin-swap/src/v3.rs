//! V3. Funding and signing require devnet and regtest. A listing has no
//! buyer and no BTC address. An agreement names the buyer *after* the hold.
//! Mainnet supports offline reconstruction and verification only. All
//! observations must come from the caller's own validated chains.
//! See docs/swap-v3.md for the remaining races and integration requirements.

use crate::{
    ChainView, Contract, DAY, Deposits, Error, HOLD, Leg, MIN_QBQ_CONFIRMATIONS, Observation,
    Result, Terms, nonzero_hex,
};
use bitcoin::{
    Address, BlockHash, CompressedPublicKey, FeeRate, Network as Bitcoin, OutPoint as BitcoinPoint,
    ScriptBuf, Transaction as BitcoinTx, TxOut as BitcoinOutput,
    absolute::LockTime,
    blockdata::constants::genesis_block,
    hashes::Hash,
    opcodes::all::{OP_CLTV, OP_DROP},
    script::Builder,
    secp256k1::{Secp256k1, SecretKey},
};
use qubiqoin_core::{
    Hash32, Network, OutPoint, TxOut,
    emission::MAX_SUPPLY,
    policy::{Branch, Policy},
};
use qubiqoin_crypto::hash::tagged_parts;
use qubiqoin_wallet_core::{Plan, Wallet, descriptor::Descriptor};
use serde::{Deserialize, Serialize};

mod claim;
pub use claim::BuyerClaim;

const HOUR: u64 = 3600;
const SKEW: u64 = 2 * HOUR;
const VERSION: u8 = 3;

/// In addition to ChainView's checks, pin genesis and prove that the original
/// output was six deep on this same best chain by the advertised start.
/// Never use listing metadata as evidence. Fail closed on stale snapshots.
pub trait View: ChainView {
    fn qbq_genesis(&self) -> Result<Hash32>;
    fn btc_genesis(&self) -> Result<BlockHash>;
    /// Required only for watcher finalization. Older adapters cannot
    /// implicitly assert a current height.
    fn qbq_height(&self) -> Result<u64> {
        Err(Error::State("missing verified QBQ tip height"))
    }
    /// MTP at the block giving this outpoint its sixth confirmation, including
    /// the block itself. Error if the output or block is missing.
    fn prelock_sixth_mtp(&self, point: OutPoint) -> Result<u64>;
    /// Check the exact script AND amount on the validated best chain and in
    /// the local Bitcoin mempool, including already-spent outputs. Unavailable
    /// or incomplete history must return an error, never an empty result.
    fn bitcoin_deposits(&self, expected: &BitcoinOutput) -> Result<Vec<BitcoinPoint>>;
}

/// No mixed or inferred pairs. The caller selects this independently
/// of the untrusted agreement. Never infer a network from counterparty data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkPair {
    DevnetRegtest,
    MainnetBitcoin,
}

impl NetworkPair {
    pub fn qbq(self) -> Network {
        match self {
            Self::DevnetRegtest => Network::Devnet,
            Self::MainnetBitcoin => Network::Mainnet,
        }
    }

    pub fn bitcoin(self) -> Bitcoin {
        match self {
            Self::DevnetRegtest => Bitcoin::Regtest,
            Self::MainnetBitcoin => Bitcoin::Bitcoin,
        }
    }

    pub fn qbq_genesis(self) -> Hash32 {
        self.qbq().params().genesis_hash()
    }

    pub fn btc_genesis(self) -> BlockHash {
        genesis_block(self.bitcoin()).block_hash()
    }

    fn require_lab(self) -> Result<()> {
        match self {
            Self::DevnetRegtest => Ok(()),
            Self::MainnetBitcoin => Err(Error::State("V3 mainnet is offline verification only")),
        }
    }

    fn local_qbq(self, view: &impl View) -> Result<u64> {
        self.require_lab()?;
        if view.qbq_genesis()? != self.qbq_genesis() {
            return Err(Error::State("wrong QBQ network"));
        }
        view.qbq_mtp()
    }

    fn local_btc(self, view: &impl View) -> Result<u64> {
        self.require_lab()?;
        if view.btc_genesis()? != self.btc_genesis() {
            return Err(Error::State("wrong Bitcoin network"));
        }
        view.btc_mtp()
    }
}

/// Public, never contains a preimage. All IDs use canonical display hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub version: u8,
    pub qbq_genesis: String,
    pub btc_genesis: String,
    pub seller_key: String,
    pub start: u64,
    pub gross_qubits: u64,
}

impl Listing {
    pub fn devnet(seller_key: Hash32, start: u64, gross_qubits: u64) -> Self {
        Self::for_pair(NetworkPair::DevnetRegtest, seller_key, start, gross_qubits)
    }

    pub fn for_pair(pair: NetworkPair, seller_key: Hash32, start: u64, gross_qubits: u64) -> Self {
        Self {
            version: VERSION,
            qbq_genesis: hex::encode(pair.qbq_genesis()),
            btc_genesis: pair.btc_genesis().to_string(),
            seller_key: hex::encode(seller_key),
            start,
            gross_qubits,
        }
    }
}

/// A single signer, single absolute time branch. There is no early
/// cancellation, counterparty, hashlock or automatic sale.
pub struct Prelock {
    pair: NetworkPair,
    listing: Listing,
    key: Hash32,
    policy: Policy,
}

impl Prelock {
    pub fn new(listing: &Listing) -> Result<Self> {
        Self::for_pair(NetworkPair::DevnetRegtest, listing)
    }

    pub fn for_pair(pair: NetworkPair, listing: &Listing) -> Result<Self> {
        if listing.version != VERSION
            || listing.qbq_genesis != hex::encode(pair.qbq_genesis())
            || listing.btc_genesis != pair.btc_genesis().to_string()
            || !(500_000_000..=u64::from(u32::MAX) - HOLD - 3 * DAY).contains(&listing.start)
            || !(100_001..=MAX_SUPPLY).contains(&listing.gross_qubits)
        {
            return Err(Error::Terms("invalid V3 listing or network pair"));
        }
        let key = nonzero_hex(&listing.seller_key)?;
        let policy = Policy::timelock_time(1, &[key], listing.start + HOLD)
            .map_err(|_| Error::Terms("invalid seller time lock"))?;
        Ok(Self {
            pair,
            listing: listing.clone(),
            key,
            policy,
        })
    }

    pub fn maturity(&self) -> u64 {
        self.listing.start + HOLD
    }

    pub fn descriptor(&self) -> String {
        Descriptor::from_policy(&self.policy).encode(self.pair.qbq())
    }

    fn output(&self) -> TxOut {
        TxOut::Pay {
            value: self.listing.gross_qubits,
            commitment: self.policy.commitment(),
        }
    }

    fn owner(&self, wallet: &Wallet) -> Result<()> {
        self.pair.require_lab()?;
        if wallet.network() != Network::Devnet
            || wallet.is_locked()
            || wallet.is_watch_only()
            || !wallet.contracts().iter().any(|r| {
                r.commitment == self.policy.commitment()
                    && r.own_keys.len() == 1
                    && r.own_keys[0].key_id == self.key
                    && r.backup_confirmed
            })
        {
            return Err(Error::State(
                "unlock seller devnet wallet and back up prelock descriptor",
            ));
        }
        Ok(())
    }

    pub fn fund(&self, seller: &mut Wallet, now: u64, rate: u64) -> Result<Plan> {
        self.owner(seller)?;
        let tip = seller.median_time_past();
        let start = self.listing.start;
        let id = self.policy.commitment();
        if now.abs_diff(tip) > SKEW
            || now.max(tip) >= start
            || start - now > SKEW
            || !seller.contract_outputs(&id).is_empty()
            || seller
                .pending_in_order()
                .iter()
                .any(|p| p.tx.outputs.iter().any(|o| o.commitment() == Some(&id)))
        {
            return Err(Error::State(
                "stale, backdated or already funded V3 prelock",
            ));
        }
        Ok(seller.fund_contract(&id, self.listing.gross_qubits, rate)?)
    }

    fn sweep(
        &self,
        wallet: &mut Wallet,
        point: OutPoint,
        destination: Hash32,
        rate: u64,
    ) -> Result<Plan> {
        self.owner(wallet)?;
        if wallet.median_time_past() < self.maturity()
            || !wallet
                .contract_outputs(&self.policy.commitment())
                .iter()
                .any(|o| o.outpoint == point && o.output == self.output() && !o.reward)
        {
            return Err(Error::State("expected the mature seller deposit"));
        }
        Ok(wallet.plan_contract_spend(&point, 0, destination, rate)?)
    }

    /// The seller can exit after maturity even if admission was late, BTC
    /// is offline, or a buyer was never found. The amount of the single
    /// output is also the net amount to quote at the same rollover fee rate.
    pub fn recover(&self, seller: &mut Wallet, point: OutPoint, rate: u64) -> Result<Plan> {
        let dest = Policy::single(self.key).map_err(|_| Error::Terms("prelock key"))?;
        self.sweep(seller, point, dest.commitment(), rate)
    }
}

/// The nested terms describe only phase two. Their listed_at is the
/// scheduled post-maturity opening, and qbq_qubits excludes the rollover
/// fee. Use new keys and a new secret, never a V1 draft or ticket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agreement {
    pub listing: Listing,
    pub prelock_txid: String,
    pub prelock_index: u32,
    pub swap: Terms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub opens: u64,
    pub rollover_before: u64,
    pub fund_btc_before: u64,
    pub reveal_before: u64,
    pub btc_refund: u64,
    pub qbq_refund: u64,
}

pub struct Trade {
    hold: Prelock,
    point: OutPoint,
    contract: Contract,
    schedule: Schedule,
    legacy_devnet: bool,
}

impl Trade {
    /// Original V3 devnet tickets. New workflows should call for_pair
    /// explicitly and require a pre-signed claim before either BTC action.
    pub fn new(agreement: &Agreement) -> Result<Self> {
        let mut old = Self::for_pair(NetworkPair::DevnetRegtest, agreement)?;
        old.legacy_devnet = true;
        Ok(old)
    }

    pub fn for_pair(pair: NetworkPair, agreement: &Agreement) -> Result<Self> {
        let hold = Prelock::for_pair(pair, &agreement.listing)?;
        let point = OutPoint {
            txid: nonzero_hex(&agreement.prelock_txid)?,
            index: agreement.prelock_index,
        };
        let t = &agreement.swap;
        // Reuse the canonical amount, compressed key and hashlock parsers.
        // This inner contract is private and its V1 timing API is never used.
        let mut contract = Contract::new(t)?;
        let gross = hold.listing.gross_qubits;
        if t.listed_at < hold.maturity()
            || hold.key == contract.seller_qbq
            || hold.key == contract.buyer_qbq
            || t.qbq_qubits >= gross
            || gross - t.qbq_qubits > gross / 4
        {
            return Err(Error::Terms("invalid V3 opening, keys or rollover fee"));
        }
        let opens = t.listed_at;
        let schedule = Schedule {
            opens,
            rollover_before: opens + 2 * HOUR,
            fund_btc_before: opens + 6 * HOUR,
            reveal_before: opens + 12 * HOUR,
            btc_refund: opens + DAY,
            qbq_refund: opens + 3 * DAY,
        };
        let claim = Branch::threshold(1, &[contract.buyer_qbq]).with_hashlock(contract.hashlock);
        let refund =
            Branch::threshold(1, &[contract.seller_qbq]).with_after_time(schedule.qbq_refund);
        let policy = Policy::new(vec![claim.clone(), refund.clone()])
            .map_err(|_| Error::Terms("invalid V3 QBQ swap"))?;
        contract.claim = policy
            .branch_index(&claim)
            .ok_or(Error::Terms("missing claim"))?;
        contract.refund = policy
            .branch_index(&refund)
            .ok_or(Error::Terms("missing refund"))?;
        contract.qbq_policy = policy;
        Ok(Self {
            hold,
            point,
            contract,
            schedule,
            legacy_devnet: false,
        })
    }

    pub fn schedule(&self) -> Schedule {
        self.schedule
    }

    /// The rollover has exactly one possible txid. Its signatures affect
    /// the witness id only. This is a search key, never an inclusion proof.
    pub fn expected_rollover(&self) -> OutPoint {
        let tx = qubiqoin_core::Transaction {
            version: qubiqoin_core::tx::TX_VERSION,
            inputs: vec![self.point],
            outputs: vec![self.contract.expected_qbq()],
            witnesses: vec![],
        };
        OutPoint {
            txid: tx.txid(),
            index: 0,
        }
    }

    /// Local regtest history lookup only. Use protected_bitcoin_deposit
    /// for authorization after checking both chains and the buyer packet.
    pub fn observation_output(&self, point: OutPoint) -> Result<BitcoinOutput> {
        self.hold.pair.require_lab()?;
        if point != self.expected_rollover() {
            return Err(Error::Funding("unexpected V3 rollover"));
        }
        Ok(self.bitcoin(point)?.expected_btc())
    }

    pub fn descriptor(&self) -> String {
        Descriptor::from_policy(&self.contract.qbq_policy).encode(self.hold.pair.qbq())
    }

    pub(crate) fn window(&self, view: &impl View, before: u64) -> Result<()> {
        let now = view.now();
        let q = self.hold.pair.local_qbq(view)?;
        let b = self.hold.pair.local_btc(view)?;
        if q.min(now) < self.schedule.opens
            || b <= self.schedule.opens
            || now.max(q).max(b) >= before
            || now.abs_diff(q) > SKEW
            || now.abs_diff(b) > SKEW
            || !(self.hold.pair.qbq().params().genesis_time..=self.hold.listing.start)
                .contains(&view.prelock_sixth_mtp(self.point)?)
        {
            return Err(Error::State(
                "V3 clock, hold proof or remaining window invalid",
            ));
        }
        Ok(())
    }

    /// Spend the exact mature prelock, deducting only the agreed fee.
    pub fn rollover(&self, seller: &mut Wallet, view: &impl View, rate: u64) -> Result<Plan> {
        self.window(view, self.schedule.rollover_before)?;
        let c = &self.contract;
        c.ensure_role(seller, c.seller_qbq)?;
        if !seller.knows_preimage(&c.hashlock)
            || !seller
                .contracts()
                .iter()
                .any(|r| r.commitment == c.qbq_policy.commitment() && r.backup_confirmed)
            || !matches!(view.qbq(self.point)?, Observation::Unspent {output, confirmations}
                if output == self.hold.output() && confirmations >= MIN_QBQ_CONFIRMATIONS)
        {
            return Err(Error::State("missing seller secret, backup or prelock"));
        }
        let plan = self
            .hold
            .sweep(seller, self.point, c.qbq_policy.commitment(), rate)?;
        if plan.psqt.tx.outputs != [c.expected_qbq()] {
            return Err(Error::Spend("rollover fee or net QBQ amount changed"));
        }
        Ok(plan)
    }

    fn qbq_leg(&self, view: &impl View, point: OutPoint) -> Result<Leg> {
        let Observation::Spent {
            output,
            spend,
            confirmations,
        } = view.qbq(self.point)?
        else {
            return Err(Error::Funding("missing prelock spend"));
        };
        if output != self.hold.output()
            || confirmations < MIN_QBQ_CONFIRMATIONS
            || spend.inputs != [self.point]
            || spend.outputs != [self.contract.expected_qbq()]
            || spend.witnesses.len() != 1
            || spend.witnesses[0].policy != self.hold.policy.encode()
            || point.index != 0
            || spend.txid() != point.txid
        {
            return Err(Error::Funding("expected the exact confirmed V3 rollover"));
        }
        self.contract.qbq_leg(view, point)
    }

    fn check_rollover(&self, view: &impl View, point: OutPoint) -> Result<()> {
        if self.qbq_leg(view, point)? != Leg::Locked {
            return Err(Error::Funding(
                "the V3 sale output is not confirmed and unspent",
            ));
        }
        Ok(())
    }

    /// Current status in (QBQ, Bitcoin) order. Both must be Claimed for
    /// settlement. These observations are never authority to sign or relay.
    pub fn legs(&self, view: &impl View, ids: &Deposits) -> Result<(Leg, Leg)> {
        self.hold.pair.local_qbq(view)?;
        self.hold.pair.local_btc(view)?;
        let point = ids.qbq_point()?;
        Ok((
            self.qbq_leg(view, point)?,
            self.bitcoin(point)?.btc_leg(view, ids.btc_point()?)?.0,
        ))
    }

    /// Bind this P2WSH to V3, both genesis hashes, the prelock, the exact
    /// rolled output, the prices and both policies. CLTV on the common
    /// prefix enforces the opening even for an externally funded script.
    fn bitcoin(&self, point: OutPoint) -> Result<Contract> {
        if point.index != 0 || point.txid == [0; 32] {
            return Err(Error::Funding("invalid V3 rollover outpoint"));
        }
        let mut c = self.contract.clone();
        let tag = tagged_parts(
            "Qubiqoin/swap/v3",
            &[
                &self.hold.pair.qbq_genesis(),
                &self.hold.pair.btc_genesis().to_byte_array(),
                &self.point.to_bytes(),
                &self.hold.policy.commitment(),
                &self.hold.listing.gross_qubits.to_le_bytes(),
                &point.to_bytes(),
                &c.qbq_policy.commitment(),
                &c.terms.qbq_qubits.to_le_bytes(),
                &c.terms.btc_sats.to_le_bytes(),
                c.btc_script.as_bytes(),
            ],
        );
        let mut script = Builder::new()
            .push_slice(tag)
            .push_opcode(OP_DROP)
            .push_lock_time(self.open_lock()?)
            .push_opcode(OP_CLTV)
            .push_opcode(OP_DROP)
            .into_bytes();
        script.extend_from_slice(c.btc_script.as_bytes());
        c.btc_script = ScriptBuf::from_bytes(script);
        Ok(c)
    }

    fn open_lock(&self) -> Result<LockTime> {
        LockTime::from_time(self.schedule.opens as u32).map_err(|_| Error::Terms("invalid opening"))
    }

    /// Call again immediately before signing and relay. Never expose a
    /// funding address in a listing or accept one from a remote peer.
    pub fn bitcoin_deposit(
        &self,
        buyer: &Wallet,
        view: &impl View,
        point: OutPoint,
        refund_key: &SecretKey,
    ) -> Result<BitcoinOutput> {
        self.hold.pair.require_lab()?;
        if !self.legacy_devnet {
            return Err(Error::State(
                "a verified buyer claim is required before BTC funding",
            ));
        }
        self.deposit_output(buyer, view, point, refund_key)
    }

    fn deposit_output(
        &self,
        buyer: &Wallet,
        view: &impl View,
        point: OutPoint,
        refund_key: &SecretKey,
    ) -> Result<BitcoinOutput> {
        self.window(view, self.schedule.fund_btc_before)?;
        self.check_rollover(view, point)?;
        self.contract.ensure_role(buyer, self.contract.buyer_qbq)?;
        if !buyer
            .contracts()
            .iter()
            .any(|r| r.commitment == self.contract.qbq_policy.commitment() && r.backup_confirmed)
        {
            return Err(Error::State("back up the buyer swap descriptor"));
        }
        let output = self.bitcoin(point)?.expected_btc();
        if CompressedPublicKey(refund_key.public_key(&Secp256k1::signing_only()))
            != self.contract.buyer_btc
            || !view.bitcoin_deposits(&output)?.is_empty()
        {
            return Err(Error::State("incorrect BTC refund key or existing deposit"));
        }
        Ok(output)
    }

    /// Signing discloses the preimage. The caller must keep it private
    /// until relay and monitor the resulting spend and both refunds.
    pub fn claim_btc(
        &self,
        seller: &Wallet,
        view: &impl View,
        ids: &Deposits,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<BitcoinTx> {
        self.hold.pair.require_lab()?;
        if !self.legacy_devnet {
            return Err(Error::State(
                "a verified buyer claim is required before disclosure",
            ));
        }
        self.reveal(seller, view, ids, key, rate)
    }

    fn reveal(
        &self,
        seller: &Wallet,
        view: &impl View,
        ids: &Deposits,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<BitcoinTx> {
        self.window(view, self.schedule.reveal_before)?;
        let point = ids.qbq_point()?;
        self.check_rollover(view, point)?;
        let c = self.bitcoin(point)?;
        c.ensure_role(seller, c.seller_qbq)?;
        if view.bitcoin_deposits(&c.expected_btc())? != [ids.btc_point()?]
            || c.btc_leg(view, ids.btc_point()?)?.0 != Leg::Locked
        {
            return Err(Error::Funding("missing confirmed V3 Bitcoin deposit"));
        }
        let secret = seller
            .preimage(&c.hashlock)
            .ok_or(Error::State("missing seller secret"))?;
        let destination = Address::p2wpkh(&c.seller_btc, Bitcoin::Regtest);
        c.sign_btc(
            ids.btc_point()?,
            key,
            Some(&secret),
            rate,
            &destination,
            self.open_lock()?,
        )
    }

    /// A confirmed BTC claim unlocks the buyer path immediately. Never
    /// apply an upper time cutoff to this recovery path.
    pub fn claim_qbq(
        &self,
        buyer: &mut Wallet,
        view: &impl View,
        ids: &Deposits,
        rate: u64,
    ) -> Result<Plan> {
        self.hold.pair.local_qbq(view)?;
        self.hold.pair.local_btc(view)?;
        self.check_rollover(view, ids.qbq_point()?)?;
        self.bitcoin(ids.qbq_point()?)?
            .plan_qbq_claim(buyer, view, ids, rate)
    }

    /// Bitcoin-only refund, including when the QBQ node is unavailable.
    pub fn refund_btc(
        &self,
        view: &impl View,
        ids: &Deposits,
        key: &SecretKey,
        rate: FeeRate,
    ) -> Result<BitcoinTx> {
        let mtp = self.hold.pair.local_btc(view)?;
        let c = self.bitcoin(ids.qbq_point()?)?;
        let point: BitcoinPoint = ids.btc_point()?;
        c.check_btc_refund(&view.btc(point)?, mtp)?;
        c.refund_btc(point, key, rate)
    }

    /// Seller refund only if no BTC was observed or the unique deposit
    /// was refunded. The unilateral chain rule is weaker.
    pub fn refund_qbq(
        &self,
        seller: &mut Wallet,
        view: &impl View,
        point: OutPoint,
        rate: u64,
    ) -> Result<Plan> {
        self.hold.pair.local_btc(view)?;
        if self.hold.pair.local_qbq(view)? < self.schedule.qbq_refund {
            return Err(Error::State("wait for the BTC refund and the QBQ deadline"));
        }
        self.check_rollover(view, point)?;
        let c = self.bitcoin(point)?;
        match view.bitcoin_deposits(&c.expected_btc())?.as_slice() {
            [] => (),
            [out] if c.btc_leg(view, *out)?.0 == Leg::Refunded => (),
            _ => {
                return Err(Error::State(
                    "ambiguous, claimed or outstanding Bitcoin deposit",
                ));
            }
        }
        self.contract.plan_qbq_refund(seller, point, rate)
    }
}
