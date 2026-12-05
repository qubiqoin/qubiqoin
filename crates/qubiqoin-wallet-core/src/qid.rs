//! Q-ID names (consensus section 9): pre-commit, register, update,
//! transfer, renew, and the atomic sale in both directions.
//!
//! Every operation is an ordinary transaction that spends the output
//! holding the name, so each is planned like any payment and then goes
//! through `sign_psqt`, the dry run of `finalize_psqt` and `broadcast`.
//!
//! **Atomic sale, offered by the seller** (section 9.5). The seller makes a
//! transaction with one input (the name record) and one output (the
//! payment to the seller) and signs the input with
//! `SINGLE | ANYONECANPAY`: the signature commits to exactly that input
//! and that output and to nothing else. The buyer verifies the offer
//! against the chain, appends funding inputs, the NAME output that makes
//! the buyer the owner, and change, and signs. Either the whole
//! transaction is confirmed or none of it. Changing the seller's output
//! (for example lowering the price) breaks the seller's signature, which
//! the buyer checks before signing anything.
//!
//! **Bid, offered by the buyer.** The buyer builds the complete
//! transaction (the record as the first input, the payment to the name's
//! current owner as the first output, the NAME output and the buyer's
//! funding and change) and signs the funding inputs with ALL. Those
//! signatures are valid only in this exact transaction, so the buyer's
//! coins move only together with the name. The seller checks the bid and
//! signs the record input.

use crate::chain::ChainSource;
use crate::error::{Result, WalletError, invalid, refused};
use crate::keys::{Purpose, os_random};
use crate::psqt::{Psqt, PsqtInput, PsqtOutput, SignerState, witness_len};
use crate::send::{InputSpec, PAY_OUTPUT_BYTES, Plan, PlanSpec, SINGLE_OWNER_INPUT_BYTES, fee_for};
use crate::state::{NameCommit, OwnedOutput, Owner};
use crate::wallet::{SignOptions, Wallet};
use qubiqoin_core::Hash32;
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::names::{is_valid_name, name_fee_for_len, registration_commit_hash};
use qubiqoin_core::policy::Policy;
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::tx::{NameOp, OutPoint, TX_VERSION, Transaction, TxOut};
use zeroize::Zeroizing;

fn name_err<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::Name(m.into()))
}

/// Where a name of the wallet stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameState {
    /// The record is active: the name resolves and can be updated.
    Active,
    /// Expired, inside the grace period: only a renewal is possible.
    Grace,
    /// No longer a record. The output is an ordinary coin and the name can
    /// be registered by anyone.
    Expired,
    /// The wallet holds the output but does not know its record.
    Unknown,
}

/// A name whose output the wallet owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedName {
    pub name: String,
    pub outpoint: OutPoint,
    /// Value held by the NAME output.
    pub value: u64,
    /// The commitment that owns the name (one of the wallet's keys).
    pub owner: Hash32,
    /// The commitment the name resolves to.
    pub target: Hash32,
    pub registered: Option<u64>,
    pub expiry: Option<u64>,
    pub state: NameState,
    /// Whether registration and expiry heights follow from blocks the
    /// wallet verified itself (as opposed to the chain source's word).
    pub verified: bool,
}

/// A pre-commitment of the wallet that has not been used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCommit {
    pub name: String,
    pub outpoint: OutPoint,
    /// Height of the block that holds the commitment, once confirmed.
    pub confirmed_height: Option<u64>,
    /// The first height at which the registration can be in a block.
    pub register_from: Option<u64>,
    /// The last height at which it can.
    pub register_until: Option<u64>,
}

impl Wallet {
    /// The names the wallet owns, by name.
    pub fn names(&self) -> Vec<OwnedName> {
        let next = self.next_height();
        let mut names: Vec<OwnedName> = self
            .state
            .outputs
            .values()
            .filter(|o| o.spent.is_none() && matches!(o.owner, Owner::Key(_)))
            .filter_map(|o| match &o.output {
                TxOut::Name {
                    value,
                    commitment,
                    name,
                    target,
                    ..
                } => Some(OwnedName {
                    name: String::from_utf8_lossy(name).into_owned(),
                    outpoint: o.outpoint,
                    value: *value,
                    owner: *commitment,
                    target: *target,
                    registered: o.name.map(|m| m.registered),
                    expiry: o.name.map(|m| m.expiry),
                    state: match o.name {
                        None => NameState::Unknown,
                        Some(m) if next <= m.expiry => NameState::Active,
                        Some(m) if next <= m.expiry.saturating_add(self.params.qid_grace) => {
                            NameState::Grace
                        }
                        Some(_) => NameState::Expired,
                    },
                    verified: o.name.is_some_and(|m| m.from_scan),
                }),
                _ => None,
            })
            .collect();
        names.sort_by(|a, b| a.name.cmp(&b.name));
        names
    }

    /// The wallet's pre-commitments that are still unspent.
    pub fn open_commits(&self) -> Vec<OpenCommit> {
        self.state
            .name_commits
            .iter()
            .filter_map(|c| {
                let confirmed = self.state.outputs.get(&c.outpoint);
                if confirmed.is_some_and(|o| o.spent.is_some()) {
                    return None;
                }
                let height = confirmed.map(|o| o.height);
                Some(OpenCommit {
                    name: c.name.clone(),
                    outpoint: c.outpoint,
                    confirmed_height: height,
                    register_from: height.map(|h| {
                        h.saturating_add(self.params.qid_commit_min)
                            .max(self.params.qid_open_height)
                    }),
                    register_until: height.map(|h| h.saturating_add(self.params.qid_commit_max)),
                })
            })
            .collect()
    }

    /// The output that holds `name`, if the wallet owns it.
    fn name_output(&self, name: &str) -> Result<&OwnedOutput> {
        self.state
            .outputs
            .values()
            .find(|o| {
                o.spent.is_none()
                    && matches!(o.owner, Owner::Key(_))
                    && matches!(&o.output, TxOut::Name { name: n, .. } if n.as_slice() == name.as_bytes())
            })
            .ok_or_else(|| WalletError::Name("the wallet does not own this name".into()))
    }

    /// Plans the pre-commitment of `name`: a NAME_COMMIT output that
    /// publishes `HP("Qubiqoin/qid/commit/v1", name, salt, owner)` and
    /// holds enough to pay for the registration.
    ///
    /// The salt is made here from the operating system's randomness and
    /// stored in the secret part of the wallet file, together with a
    /// record of the commitment, before anything is signed. **Save the
    /// wallet before broadcasting**: without the salt the registration
    /// cannot be made.
    pub fn plan_name_commit(&mut self, name: &str, fee_rate: u64) -> Result<Plan> {
        self.plan_name_commit_for(name, None, fee_rate)
    }

    /// [`Wallet::plan_name_commit`] for a name that will resolve to
    /// `target` (the owner's own address when `None`).
    ///
    /// A pre-commitment binds the whole registration: the name, the salt,
    /// the owner, the address the name will resolve to, and the output
    /// that carries the pre-commitment (consensus section 9.3). The
    /// registration can therefore only be made with the target given here;
    /// it can be changed with an update once the name is registered.
    pub fn plan_name_commit_for(
        &mut self,
        name: &str,
        target: Option<Hash32>,
        fee_rate: u64,
    ) -> Result<Plan> {
        if !is_valid_name(name.as_bytes()) {
            return name_err(
                "not a valid name: 3 to 32 of a-z, 0-9 and -, no - at either end, no --",
            );
        }
        let owner = self.issue_next(Purpose::Name)?;
        let mut salt = Zeroizing::new([0u8; 32]);
        os_random(salt.as_mut())?;
        // The owner's key also controls the NAME_COMMIT output.
        let hash = registration_commit_hash(
            name.as_bytes(),
            &salt,
            &owner.commitment,
            &target.unwrap_or(owner.commitment),
            &owner.commitment,
        );
        // Enough for the registration to need no other input: the name
        // fee, the value of the NAME output and the fee of a transaction
        // with this one input and the NAME output.
        let register_size = 6 + SINGLE_OWNER_INPUT_BYTES + 107 + name.len() + PAY_OUTPUT_BYTES;
        let value = name_fee_for_len(name.len())
            .saturating_add(self.state.settings.name_value)
            .saturating_add(fee_for(register_size, fee_rate));
        let plan = self.plan(PlanSpec::pay(
            vec![TxOut::NameCommit {
                value,
                commitment: owner.commitment,
                commit_hash: hash,
            }],
            fee_rate,
        ))?;
        self.secrets.items.insert(hash, salt);
        self.state.name_commits.push(NameCommit {
            name: name.to_string(),
            commit_hash: hash,
            owner: owner.path,
            owner_commitment: owner.commitment,
            outpoint: OutPoint {
                txid: plan.psqt.txid(),
                index: 0,
            },
            target,
        });
        Ok(plan)
    }

    /// Plans the registration of `name` with the wallet's matured
    /// pre-commitment. The name resolves to the target the pre-commitment
    /// was made for ([`Wallet::plan_name_commit_for`]). `target` is checked
    /// against it: `None` asks for nothing, `Some` must be that very
    /// target, because consensus accepts no other.
    pub fn plan_name_register(
        &mut self,
        name: &str,
        target: Option<Hash32>,
        fee_rate: u64,
        source: &dyn ChainSource,
    ) -> Result<Plan> {
        let next = self.next_height();
        if next < self.params.qid_open_height {
            return name_err(format!(
                "registration opens at height {}",
                self.params.qid_open_height
            ));
        }
        // The newest unspent pre-commitment for the name.
        let Some((commit, output)) = self
            .state
            .name_commits
            .iter()
            .rev()
            .filter(|c| c.name == name)
            .find_map(|c| {
                let o = self.state.outputs.get(&c.outpoint)?;
                o.spent.is_none().then_some((c.clone(), o))
            })
        else {
            return name_err(
                "no confirmed pre-commitment for this name: commit first and wait for it to be in a block",
            );
        };
        let age = next.saturating_sub(output.height);
        if age < self.params.qid_commit_min {
            return name_err(format!(
                "the pre-commitment matures in {} more blocks",
                self.params.qid_commit_min - age
            ));
        }
        if age > self.params.qid_commit_max {
            return name_err("the pre-commitment is too old: commit again");
        }
        if let Some(info) = source.name_record(name.as_bytes())?
            && info.record.is_live(next, self.params.qid_grace)
        {
            return name_err("the name is registered already");
        }
        let Some(salt) = self.secrets.items.get(&commit.commit_hash) else {
            return name_err("the salt of the pre-commitment is not in this wallet");
        };
        let committed_target = commit.target.unwrap_or(commit.owner_commitment);
        // A pre-commitment made before the rule bound the target and the
        // committing output (consensus section 9.3) carries another hash:
        // no registration can match it any more.
        if registration_commit_hash(
            name.as_bytes(),
            salt,
            &commit.owner_commitment,
            &committed_target,
            &commit.owner_commitment,
        ) != commit.commit_hash
        {
            return name_err(
                "this pre-commitment was made under an earlier rule and can no longer be used for a registration: commit the name again (its coins can be spent like any others once it is too old)",
            );
        }
        if target.is_some_and(|t| t != committed_target) {
            return name_err(
                "the pre-commitment of this name was made for another target address, and a pre-commitment binds it: register without naming a target and change it afterwards with an update, or commit again for this target",
            );
        }
        let input = self.own_input(output)?;
        let outputs = vec![TxOut::Name {
            value: self.state.settings.name_value,
            commitment: commit.owner_commitment,
            op: NameOp::Register { salt: **salt },
            name: name.as_bytes().to_vec(),
            target: committed_target,
        }];
        self.plan(PlanSpec {
            required: vec![input],
            ..PlanSpec::pay(outputs, fee_rate)
        })
    }

    /// The plan of an UPDATE or RENEW of a name the wallet owns.
    fn plan_name_op(
        &mut self,
        name: &str,
        op: NameOp,
        owner: Option<Hash32>,
        target: Option<Hash32>,
        fee_rate: u64,
    ) -> Result<Plan> {
        let next = self.next_height();
        let record = self.name_output(name)?;
        let TxOut::Name {
            value,
            commitment,
            target: old_target,
            ..
        } = &record.output
        else {
            return name_err("the wallet does not own this name");
        };
        if let Some(meta) = record.name {
            let period = self.params.qid_period;
            match op {
                NameOp::Update if next > meta.expiry => {
                    return name_err("the name has expired: renew it first");
                }
                NameOp::Renew => {
                    if next > meta.expiry.saturating_add(self.params.qid_grace) {
                        return name_err(
                            "the grace period is over: the name must be registered again",
                        );
                    }
                    let new_expiry = meta.expiry.max(next).saturating_add(period);
                    if new_expiry.saturating_sub(next) > period.saturating_mul(2) {
                        return name_err(
                            "the name is already renewed as far ahead as the rules allow",
                        );
                    }
                }
                _ => {}
            }
        }
        let outputs = vec![TxOut::Name {
            value: *value,
            commitment: owner.unwrap_or(*commitment),
            op,
            name: name.as_bytes().to_vec(),
            target: target.unwrap_or(*old_target),
        }];
        let input = self.own_input(record)?;
        self.plan(PlanSpec {
            required: vec![input],
            ..PlanSpec::pay(outputs, fee_rate)
        })
    }

    /// Plans a change of the address the name resolves to.
    pub fn plan_name_update(&mut self, name: &str, target: Hash32, fee_rate: u64) -> Result<Plan> {
        self.plan_name_op(name, NameOp::Update, None, Some(target), fee_rate)
    }

    /// Plans handing the name to `new_owner`. The name then resolves to
    /// `new_target` (the new owner's commitment when `None`).
    pub fn plan_name_transfer(
        &mut self,
        name: &str,
        new_owner: Hash32,
        new_target: Option<Hash32>,
        fee_rate: u64,
    ) -> Result<Plan> {
        self.plan_name_op(
            name,
            NameOp::Update,
            Some(new_owner),
            Some(new_target.unwrap_or(new_owner)),
            fee_rate,
        )
    }

    /// Plans a renewal: the expiry moves one period further. The fee
    /// includes the name fee of consensus.
    pub fn plan_name_renew(&mut self, name: &str, fee_rate: u64) -> Result<Plan> {
        self.plan_name_op(name, NameOp::Renew, None, None, fee_rate)
    }

    // ---- Atomic sale ----

    /// Offers `name` for `price` qubit: a PSQT with one input (the name
    /// record), one output (`price` to a fresh address of this wallet) and
    /// this wallet's signature under `SINGLE | ANYONECANPAY`.
    ///
    /// Whoever completes the transaction gets the name; the seller gets
    /// exactly the output signed here or nothing. The offer stays valid
    /// until the record is spent: to withdraw it, update or renew the name.
    /// The offer is kept among the wallet's stored PSQTs until then.
    pub fn offer_name_sale(&mut self, name: &str, price: u64, opts: &SignOptions) -> Result<Psqt> {
        if price == 0 {
            return invalid("the price must be more than nothing");
        }
        let next = self.next_height();
        let record = self.name_output(name)?;
        if record.name.is_some_and(|m| next > m.expiry) {
            return name_err("the name has expired: renew it before selling it");
        }
        let mut input = self.own_input(record)?;
        input.sighash = SighashFlag::SingleAnyoneCanPay;
        let pay_to = self.issue_next(Purpose::Receive)?;
        let tx = Transaction {
            version: TX_VERSION,
            inputs: vec![input.outpoint],
            outputs: vec![TxOut::Pay {
                value: price,
                commitment: pay_to.commitment,
            }],
            witnesses: Vec::new(),
        };
        let mut psqt = Psqt::create(
            self.domain,
            tx,
            vec![PsqtInput {
                spent: input.spent,
                spent_height: input.spent_height,
                reward: input.reward,
                sighash: input.sighash.to_u8(),
                policy: input.policy,
                branch: input.branch,
                preimage: None,
                hints: input.hints,
                auths: Vec::new(),
            }],
            vec![PsqtOutput {
                hint: Some(pay_to.path),
            }],
        )?;
        self.sign_psqt(
            &mut psqt,
            &SignOptions {
                allow_non_all: true,
                ..*opts
            },
        )?;
        self.store_psqt(&psqt, &format!("sale offer: {name}.q"));
        Ok(psqt)
    }

    /// Checks a sale offer against the chain and plans the purchase.
    ///
    /// Verified before anything is planned or signed:
    ///
    /// * the offer is for this network and has exactly one input and one
    ///   PAY output;
    /// * the input is the outpoint of the name's record on the chain, the
    ///   record is active, and the spent output shown in the offer is
    ///   exactly the one on the chain;
    /// * the seller's authorizations are complete, were made under
    ///   `SINGLE | ANYONECANPAY`, and verify for that input and that
    ///   output (so any change to the offer, such as a lower price, is
    ///   caught here);
    /// * the price is not above `max_price`.
    ///
    /// The plan appends the NAME output that makes this wallet the owner
    /// (resolving to `target`, or to the new owner key's address), funding
    /// and change. Sign, dry-run and broadcast it as usual.
    pub fn accept_name_sale(
        &mut self,
        offer: &Psqt,
        max_price: u64,
        target: Option<Hash32>,
        fee_rate: u64,
        source: &dyn ChainSource,
    ) -> Result<Plan> {
        self.require_synced(source)?;
        offer.check()?;
        if offer.domain != self.domain {
            return refused("the offer is for another network or another chain");
        }
        let ([outpoint], [entry], [TxOut::Pay { value: price, .. }]) = (
            offer.tx.inputs.as_slice(),
            offer.inputs.as_slice(),
            offer.tx.outputs.as_slice(),
        ) else {
            return refused("a sale offer has exactly one input and one payment output");
        };
        let TxOut::Name { name, .. } = &entry.spent else {
            return refused("the offer does not spend a name");
        };
        let next = self.next_height();
        let on_chain = source.name_record(name)?;
        let Some(info) = on_chain.filter(|i| i.record.outpoint == *outpoint) else {
            return refused("the offered input is not the record of the name on the chain");
        };
        if !info.record.is_active(next) {
            return refused("the offered name has expired");
        }
        let shown = Utxo {
            output: entry.spent.clone(),
            height: entry.spent_height,
            reward: entry.reward,
        };
        if source.utxo(outpoint)? != Some(shown) || info.output != entry.spent {
            return refused("the offer shows another output than the chain holds");
        }
        // The seller's signatures, for exactly this input and this output.
        let policy = Policy::decode(&entry.policy)?;
        let Some(branch) = policy.branch(entry.branch) else {
            return refused("the offer selects a branch its policy does not have");
        };
        if branch.hashlock.is_some() != entry.preimage.is_some() {
            return refused("the offer lacks a hash-lock preimage");
        }
        let acp = SighashFlag::SingleAnyoneCanPay.to_u8();
        let states = offer.signer_states(0)?;
        let complete = entry
            .auths
            .iter()
            .zip(&states)
            .filter(|(a, (_, s))| a.sighash_flag == acp && *s == SignerState::Complete)
            .count();
        if entry.sighash != acp || complete < branch.k as usize || states.len() != complete {
            return refused(
                "the seller's signature does not verify for this offer: it was changed or is incomplete",
            );
        }
        if *price > max_price {
            return refused(format!(
                "the offer asks {price} qubit, more than the {max_price} qubit agreed"
            ));
        }
        let owner = self.issue_next(Purpose::Name)?;
        let seller_input = InputSpec {
            outpoint: *outpoint,
            spent: entry.spent.clone(),
            spent_height: entry.spent_height,
            reward: entry.reward,
            policy: entry.policy.clone(),
            branch: entry.branch,
            preimage: entry.preimage,
            sighash: SighashFlag::SingleAnyoneCanPay,
            hints: Vec::new(),
            auths: entry.auths.clone(),
            assumed_witness_len: 0,
        };
        let outputs = vec![
            offer.tx.outputs.first().cloned().unwrap_or(TxOut::Data {
                payload: Vec::new(),
            }),
            TxOut::Name {
                value: self.state.settings.name_value,
                commitment: owner.commitment,
                op: NameOp::Update,
                name: name.clone(),
                target: target.unwrap_or(owner.commitment),
            },
        ];
        self.plan(PlanSpec {
            required: vec![seller_input],
            ..PlanSpec::pay(outputs, fee_rate)
        })
    }

    /// Plans a bid of `price` qubit for a name someone else owns: the
    /// complete transaction, to be signed by this wallet (its funding
    /// inputs, with ALL) and then handed to the name's owner as a PSQT.
    ///
    /// The payment goes to the commitment that owns the name now. The fee
    /// assumes that the owner's policy is a single-owner one.
    pub fn plan_name_bid(
        &mut self,
        name: &str,
        price: u64,
        target: Option<Hash32>,
        fee_rate: u64,
        source: &dyn ChainSource,
    ) -> Result<Plan> {
        self.require_synced(source)?;
        let next = self.next_height();
        let Some(info) = source.name_record(name.as_bytes())? else {
            return name_err("the name is not registered");
        };
        let TxOut::Name {
            commitment: seller, ..
        } = &info.output
        else {
            return name_err("the source returned no name record");
        };
        if !info.record.is_active(next) {
            return name_err("the name has expired");
        }
        if self.is_own_key_address(seller) {
            return name_err("the wallet owns this name already");
        }
        let Some(utxo) = source.utxo(&info.record.outpoint)? else {
            return name_err("the record of the name is not an unspent output");
        };
        if utxo.output != info.output {
            return name_err("the source contradicts itself about the name");
        }
        let owner = self.issue_next(Purpose::Name)?;
        let record_input = InputSpec {
            outpoint: info.record.outpoint,
            spent: utxo.output,
            spent_height: utxo.height,
            reward: utxo.reward,
            policy: Vec::new(),
            branch: 0,
            preimage: None,
            sighash: SighashFlag::All,
            hints: Vec::new(),
            auths: Vec::new(),
            assumed_witness_len: witness_len(crate::send::SINGLE_OWNER_POLICY_LEN, 1, false),
        };
        let outputs = vec![
            TxOut::Pay {
                value: price,
                commitment: *seller,
            },
            TxOut::Name {
                value: self.state.settings.name_value,
                commitment: owner.commitment,
                op: NameOp::Update,
                name: name.as_bytes().to_vec(),
                target: target.unwrap_or(owner.commitment),
            },
        ];
        self.plan(PlanSpec {
            required: vec![record_input],
            ..PlanSpec::pay(outputs, fee_rate)
        })
    }

    /// Checks a bid for one of the wallet's names and signs the record
    /// input. Refused unless the transaction spends the wallet's record of
    /// the name as shown in the wallet's own records, pays at least
    /// `min_price` to an address of this wallet, and contains exactly one
    /// NAME output, an UPDATE of the same name.
    ///
    /// The returned PSQT is complete if the bidder signed; pass it to
    /// `finalize_psqt` (which verifies the bidder's signatures and inputs
    /// against the chain) and `broadcast`.
    pub fn accept_name_bid(
        &self,
        bid: &Psqt,
        min_price: u64,
        source: &dyn ChainSource,
        opts: &SignOptions,
    ) -> Result<Psqt> {
        self.require_synced(source)?;
        bid.check()?;
        if bid.domain != self.domain {
            return refused("the bid is for another network or another chain");
        }
        let (Some(outpoint), Some(entry)) = (bid.tx.inputs.first(), bid.inputs.first()) else {
            return refused("the bid has no input");
        };
        let Some(record) = self
            .state
            .outputs
            .get(outpoint)
            .filter(|o| o.spent.is_none())
        else {
            return refused("the first input of the bid is not a name of this wallet");
        };
        let (TxOut::Name { name, .. }, Owner::Key(path)) = (&record.output, record.owner) else {
            return refused("the first input of the bid is not a name of this wallet");
        };
        if entry.spent != record.output || entry.spent_height != record.height || entry.reward {
            return refused("the bid shows another output than this wallet holds");
        }
        // A bid spends the bidder's coins and the name, nothing else of
        // this wallet's.
        if bid
            .tx
            .inputs
            .iter()
            .skip(1)
            .any(|i| self.state.outputs.contains_key(i))
        {
            return refused("the bid spends other outputs of this wallet");
        }
        match bid.tx.outputs.first() {
            Some(TxOut::Pay { value, commitment })
                if self.is_own_key_address(commitment) && *value >= min_price => {}
            _ => {
                return refused(
                    "the first output of the bid does not pay this wallet the agreed price",
                );
            }
        }
        let name_outputs: Vec<&TxOut> = bid
            .tx
            .outputs
            .iter()
            .filter(|o| matches!(o, TxOut::Name { .. }))
            .collect();
        match name_outputs.as_slice() {
            [
                TxOut::Name {
                    name: n,
                    op: NameOp::Update,
                    ..
                },
            ] if n == name => {}
            _ => return refused("the bid does not hand over exactly this name"),
        }
        let Some(key) = self.key_entry(&path) else {
            return refused("the key of the name is not in this wallet");
        };
        let mut psqt = bid.clone();
        if let Some(input) = psqt.inputs.first_mut() {
            if !input.policy.is_empty() && input.policy != Policy::single(key.key_id)?.encode() {
                return refused("the bid states another policy for the name than the wallet's");
            }
            input.policy = Policy::single(key.key_id)?.encode();
            input.branch = 0;
            input.sighash = SighashFlag::All.to_u8();
        }
        psqt.check()?;
        // Only the record input is signed, whatever else the bid contains.
        self.sign_psqt(
            &mut psqt,
            &SignOptions {
                allow_non_all: false,
                source: Some(source),
                only_inputs: Some(&[0]),
                ..*opts
            },
        )?;
        Ok(psqt)
    }
}
