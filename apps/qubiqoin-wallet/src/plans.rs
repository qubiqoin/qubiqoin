//! Desktop contract workflows. The descriptor and PSQT are wallet-core's
//! portable formats. A participant signs one known, unspent output at a
//! time. Other devices' transactions are rebuilt here before any review.
use crate::{
    amount,
    app::{App, Session},
    chain::{Mode, NodeSource, format_outpoint, parse_hash, parse_outpoint},
    server::with_wallet,
    spend::{self, PendingPlan, PlanKind},
    view::address_of,
};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use qubiqoin_core::{
    Hash32, Network, address::Address, policy::Policy, sighash::SighashFlag, tx::OutPoint,
};
use qubiqoin_wallet_core::{
    ChainSource, FeeEstimate, Plan, Psqt, SignOptions, Wallet,
    descriptor::{self, Blocker, Delay, Descriptor, Lock, SpendPath},
    psqt::{SignerState, witness_len},
    send::fee_for,
    state::PendingStatus,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) mod collateral;

const BACKUP: &str = "Back up the full descriptor outside this wallet before continuing.";
const EXCHANGE_LABEL: &str = "Exchanger deposit";
const OWNER_RETURN: &str = "return_to_owner";
const TRACKED: &str = "Automatic return tracked. Check Locks and returns in Exchanger.";
const TRACKING_UNKNOWN: &str = "Check automatic return status in Exchanger before continuing.";

// Contract keys come from the receive chain. Keep them out of the default
// receive field, including before the other participants send their IDs.
fn reservation(address: &str) -> String {
    format!("contract-key:v1:{address}")
}

pub(crate) fn reserved(w: &Wallet, address: &str) -> bool {
    w.state().labels.contains_key(&reservation(address))
}

// This review can produce an incomplete PSQT only. Final transactions go
// through the desktop's existing PendingPlan, review and broadcast path.
pub(crate) struct SignatureReview {
    id: String,
    wallet: String,
    created: Instant,
    descriptor: String,
    plan: Plan,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    wallet: String,
    args: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Key {},
    Preview {
        template: Template,
    },
    Inspect {
        descriptor: String,
    },
    Save {
        descriptor: String,
        backed_up: bool,
    },
    Fund {
        descriptor: String,
        amount: String,
    },
    Spend {
        descriptor: String,
        outpoint: String,
        destination: String,
        psqt: Option<String>,
    },
    Share {
        id: String,
        acknowledged: bool,
    },
    Discard {
        id: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Template {
    Vault {
        keys: Vec<String>,
        required: u8,
        height: Option<u32>,
    },
    Inheritance {
        owner: String,
        heir: String,
        blocks: u32,
    },
    Escrow {
        buyer: String,
        seller: String,
        arbiter: String,
    },
}

fn key(text: &str) -> Result<Hash32> {
    parse_hash(text).context("Enter a public key ID of 64 hexadecimal characters.")
}

impl Template {
    fn build(self) -> Result<Descriptor> {
        let descriptor = match self {
            Self::Vault {
                keys,
                required: k,
                height,
            } => {
                ensure!((1..=16).contains(&keys.len()), "Choose up to 16 keys.");
                let mut keys = keys.iter().map(|v| key(v)).collect::<Result<Vec<_>>>()?;
                keys.sort_unstable();
                match height {
                    Some(height) => Descriptor::Timelock {
                        lock: Lock::Height(height.into()),
                        k,
                        keys,
                    },
                    None => Descriptor::Multi { k, keys },
                }
            }
            Self::Inheritance {
                owner,
                heir,
                blocks,
            } => Descriptor::Inherit {
                owner: key(&owner)?,
                heir: key(&heir)?,
                delay: Delay::Older(blocks),
            },
            Self::Escrow {
                buyer,
                seller,
                arbiter,
            } => Descriptor::Escrow {
                buyer: key(&buyer)?,
                seller: key(&seller)?,
                arbiter: key(&arbiter)?,
            },
        };
        descriptor.policy()?;
        Ok(descriptor)
    }
}

fn payment_key(key: Hash32) -> Result<Hash32> {
    Ok(Policy::single(key)?.commitment())
}

struct Contract {
    descriptor: Descriptor,
    commitment: Hash32,
    own: Hash32,
    kind: &'static str,
    rule: String,
    members: Vec<(&'static str, Hash32)>,
}

impl Contract {
    // Recovery must follow the verified policy. A wallet label alone cannot
    // authorize a return, and a reimported descriptor may have lost its label.
    fn owner_return_at(&self) -> Option<u64> {
        match &self.descriptor {
            Descriptor::Timelock {
                lock: Lock::Time(t),
                k: 1,
                keys,
            } if keys.as_slice() == [self.own] => Some(*t),
            _ => None,
        }
    }

    fn exchange_deposit(&self, w: &Wallet) -> bool {
        self.owner_return_at().is_some()
            && w.contracts()
                .iter()
                .any(|r| r.commitment == self.commitment && r.label == EXCHANGE_LABEL)
    }

    fn parse(w: &Wallet, text: &str) -> Result<Self> {
        ensure!(text.len() <= 1200, "The descriptor is too long.");
        let (network, d) = descriptor::parse(text)?;
        ensure!(
            network == w.network(),
            "Use a descriptor for this wallet's network."
        );
        let commitment = d.policy()?.commitment();
        let (kind, rule, members) = match &d {
            Descriptor::Multi { k, keys } | Descriptor::Timelock { k, keys, .. } => {
                ensure!(*k >= 2 || keys.len() == 1, "Choose at least two signatures for a shared vault.");
                let lock = match &d {
                    Descriptor::Timelock { lock: Lock::Height(h), .. } => format!(" from block {h}"),
                    Descriptor::Timelock { lock: Lock::Time(t), .. } => format!(" from chain median time {t} (Unix seconds)"),
                    _ => String::new(),
                };
                ("vault", format!("{k} of {} signatures required{lock}.", keys.len()),
                    keys.iter().map(|k| ("Signer", *k)).collect::<Vec<_>>())
            }
            Descriptor::Inherit { owner, heir, delay } => {
                let condition = match delay {
                    Delay::Older(n) => format!("once each deposit is {n} blocks old"),
                    Delay::Height(h) => format!("from block {h}"),
                };
                ("inheritance", format!("The owner can always spend. The heir can also spend {condition}."),
                    vec![("Owner", *owner), ("Heir", *heir)])
            }
            Descriptor::Escrow { buyer, seller, arbiter } => (
                "escrow", "Any two of the buyer, seller and arbiter can spend. The chain enforces signatures only.".into(),
                vec![("Buyer", *buyer), ("Seller", *seller), ("Arbiter", *arbiter)]),
            _ => bail!("Use a vault, inheritance or escrow descriptor."),
        };
        let mut own = None;
        for (i, (_, id)) in members.iter().enumerate() {
            ensure!(
                *id != [0; 32] && !members[..i].iter().any(|(_, k)| k == id),
                "Use a different valid public key for each participant."
            );
            if w.is_own_key_address(&payment_key(*id)?) {
                ensure!(
                    own.is_none(),
                    "Use independent wallets. This wallet controls more than one participant."
                );
                own = Some(*id);
            }
        }
        let own = own.context("This wallet must hold one participant's key. Generate a key here or open the matching wallet.")?;
        // A 2-of-3 and all permutations of the same escrow roles have the
        // same policy. Never silently reinterpret a saved descriptor.
        if let Some(r) = w.contracts().iter().find(|r| r.commitment == commitment) {
            ensure!(
                r.descriptor == text && r.policy == d.policy()?.encode(),
                "This address is already saved under different terms. Check every role."
            );
        }
        Ok(Self {
            descriptor: d,
            commitment,
            own,
            kind,
            rule,
            members,
        })
    }

    fn check_funding(&self, w: &Wallet) -> Result<()> {
        match self.descriptor {
            Descriptor::Inherit { owner, .. } => {
                ensure!(self.own == owner, "Only the owner funds an inheritance.")
            }
            Descriptor::Escrow { buyer, .. } => {
                ensure!(self.own == buyer, "Only the buyer funds an escrow.")
            }
            _ => {}
        }
        match self.descriptor {
            Descriptor::Timelock {
                lock: Lock::Height(h),
                ..
            }
            | Descriptor::Inherit {
                delay: Delay::Height(h),
                ..
            } => ensure!(
                h > w.next_height(),
                "Choose a future block height before funding."
            ),
            Descriptor::Timelock {
                lock: Lock::Time(t),
                ..
            } => ensure!(t > w.median_time_past(), "The time lock is already open."),
            _ => {}
        }
        Ok(())
    }

    fn saved(&self, w: &Wallet) -> Result<()> {
        let record = w
            .contracts()
            .iter()
            .find(|r| r.commitment == self.commitment)
            .context("Save the descriptor in this wallet first.")?;
        ensure!(record.backup_confirmed, BACKUP);
        ensure!(
            record.own_keys.len() == 1 && record.own_keys[0].key_id == self.own,
            "Re-import the descriptor to check your signing key."
        );
        Ok(())
    }

    fn details(&self, w: &Wallet) -> Result<Value> {
        self.details_with_tracking(w, None)
    }

    fn details_with_tracking(&self, w: &Wallet, app: Option<&App>) -> Result<Value> {
        let members = self
            .members
            .iter()
            .map(|(role, k)| {
                Ok(json!({
                    "role":role, "key":hex::encode(k), "own":self.own == *k,
                    "address":address_of(w.network(), &payment_key(*k)?),
                }))
            })
            .collect::<Result<Vec<_>>>()?;
        let record = w
            .contracts()
            .iter()
            .find(|r| r.commitment == self.commitment);
        let owner_return_at = self.owner_return_at();
        let mut exchange_deposit = self.exchange_deposit(w);
        let outputs = w.contract_outputs(&self.commitment).into_iter().map(|o| {
            let path = path_for(w, &self.commitment, &o.outpoint)?;
            let tracking = match app {
                Some(app) if owner_return_at.is_some() => crate::market::funding::tracks_qbq_return(app, w, &o.outpoint),
                _ => Ok(false),
            };
            let tracked = matches!(tracking, Ok(true));
            exchange_deposit |= tracked;
            let blocked = if tracked {
                Some(TRACKED.to_string())
            } else if tracking.is_err() {
                Some(TRACKING_UNKNOWN.to_string())
            } else if pending(w, &o.outpoint) {
                Some("Spend pending confirmation".to_string())
            } else { lock_reason(&path) };
            let claim_height = match self.descriptor {
                Descriptor::Inherit { delay: Delay::Older(n), .. } => Some(o.height.saturating_add(n.into())),
                Descriptor::Inherit { delay: Delay::Height(h), .. } => Some(h),
                _ => None,
            };
            Ok(json!({
                "outpoint":format_outpoint(&o.outpoint), "value":o.output.value(), "height":o.height,
                "blocked":blocked, "required":path.required, "claim_height":claim_height,
                "automatic_return":tracked,
            }))
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({
            "kind":self.kind, "rule":self.rule, "members":members,
            "owner_return_at":owner_return_at, "exchange_deposit":exchange_deposit,
            "address":address_of(w.network(),&self.commitment), "descriptor":self.descriptor.encode(w.network()),
            "backup":record.is_some_and(|r| r.backup_confirmed),
            "funding_blocked":if exchange_deposit {Some("This Exchanger deposit is for recovery only.".to_string())} else {self.check_funding(w).err().map(|e| e.to_string())},
            "renewable":matches!(self.descriptor, Descriptor::Inherit { owner, delay: Delay::Older(_), .. } if owner == self.own),
            "outputs":outputs,
        }))
    }

    // A release or refund pays the corresponding single-key address.
    // A participant can verify this from the descriptor on each device.
    fn destination(&self, w: &Wallet, text: &str) -> Result<(Hash32, &'static str)> {
        if text == OWNER_RETURN {
            ensure!(
                self.owner_return_at().is_some(),
                "A return requires a single-owner time lock."
            );
            return Ok((payment_key(self.own)?, "Return to this wallet"));
        }
        ensure!(
            !self.exchange_deposit(w),
            "Return this deposit to its original owner."
        );
        Ok(match (&self.descriptor, text) {
            (Descriptor::Escrow { seller, .. }, "release") => {
                (payment_key(*seller)?, "Release to seller")
            }
            (Descriptor::Escrow { buyer, .. }, "refund") => (payment_key(*buyer)?, "Refund buyer"),
            (
                Descriptor::Inherit {
                    owner,
                    delay: Delay::Older(_),
                    ..
                },
                "renew",
            ) if *owner == self.own => (self.commitment, "Restart the heir's delay"),
            (Descriptor::Inherit { owner, .. }, "claim") => (
                payment_key(self.own)?,
                if *owner == self.own {
                    "Withdraw as owner"
                } else {
                    "Claim as heir"
                },
            ),
            (Descriptor::Multi { .. } | Descriptor::Timelock { .. }, _) => {
                let address = Address::decode_for(w.network(), text)
                    .context("Enter a payout address for this network.")?;
                ensure!(
                    !w.contracts()
                        .iter()
                        .any(|r| r.commitment == address.commitment),
                    "Choose a receiving address outside your saved contracts."
                );
                (address.commitment, "Withdraw from vault")
            }
            _ => bail!("This action is unavailable for your role."),
        })
    }
}

fn pending(w: &Wallet, point: &OutPoint) -> bool {
    w.pending()
        .iter()
        .any(|p| p.status == PendingStatus::Broadcast && p.tx.inputs.contains(point))
}

fn require_manual_return(app: &App, wallet: &Wallet, point: &OutPoint) -> Result<()> {
    let tracked = crate::market::funding::tracks_qbq_return(app, wallet, point)
        .map_err(|_| anyhow::anyhow!(TRACKING_UNKNOWN))?;
    ensure!(!tracked, TRACKED);
    Ok(())
}

fn path_for(w: &Wallet, commitment: &Hash32, point: &OutPoint) -> Result<SpendPath> {
    w.spend_paths(commitment, Some(point))?
        .into_iter()
        .find(SpendPath::can_sign)
        .context("No signing path belongs to this wallet.")
}

fn lock_reason(path: &SpendPath) -> Option<String> {
    path.blockers.iter().find_map(|block| match block {
        Blocker::NeedCosigners { .. } => None,
        Blocker::TooYoung {
            spendable_at: height,
        }
        | Blocker::LockedUntilHeight(height) => Some(format!("Locked until block {height}")),
        Blocker::LockedUntilTime(t) => Some(format!("Locked until chain median time {t}")),
        _ => Some("No signing path available".into()),
    })
}

impl SignatureReview {
    pub(crate) fn valid(&self) -> bool {
        self.created.elapsed() < Duration::from_secs(300)
    }
}

fn verify_output(
    w: &Wallet,
    source: &dyn ChainSource,
    c: &Contract,
    point: &OutPoint,
) -> Result<SpendPath> {
    c.saved(w)?;
    let coin = w
        .contract_outputs(&c.commitment)
        .into_iter()
        .find(|o| o.outpoint == *point)
        .context("Choose a confirmed, unspent deposit of this contract.")?;
    ensure!(!pending(w, point), "A spend of this deposit is pending.");
    let actual = source
        .utxo(point)?
        .context("The deposit was spent or is unavailable.")?;
    ensure!(
        actual.output == coin.output
            && actual.height == coin.height
            && actual.reward == coin.reward,
        "The deposit has changed. Sync and check it again."
    );
    let path = path_for(w, &c.commitment, point)?;
    if let Some(reason) = lock_reason(&path) {
        bail!("{reason}");
    }
    Ok(path)
}

// Require enough value to spend this deposit at today's fee rate, even
// when a large number of dual signatures makes a withdrawal expensive.
fn minimum_deposit(w: &Wallet, c: &Contract, rate: u64) -> Result<u64> {
    let policy = c.descriptor.policy()?;
    let k = policy
        .branches()
        .iter()
        .map(|b| b.k)
        .max()
        .context("Missing signing path.")?;
    let size = 6
        + qubiqoin_core::tx::OUTPOINT_LEN
        + qubiqoin_wallet_core::send::PAY_OUTPUT_BYTES
        + witness_len(policy.encoded_len(), k.into(), false);
    let fee = fee_for(size, rate);
    ensure!(
        fee <= w.settings().fee_ceiling,
        "The withdrawal fee would exceed your fee ceiling."
    );
    Ok(fee.saturating_add(w.dust_threshold(rate)))
}

fn fund(w: &mut Wallet, c: &Contract, value: u64, rate: u64) -> Result<Plan> {
    c.saved(w)?;
    c.check_funding(w)?;
    let min = minimum_deposit(w, c, rate)?;
    ensure!(
        value >= min,
        "Deposit at least {} to cover a withdrawal at the current fee rate.",
        amount::with_unit(min)
    );
    Ok(w.fund_contract(&c.commitment, value, rate)?)
}

// Rebuild the sweep locally. Only an exact match of the transaction, spent
// output, policy, branch, domain and fees may contribute signatures.
fn withdrawal(
    w: &mut Wallet,
    source: &dyn ChainSource,
    c: &Contract,
    point: OutPoint,
    destination: &str,
    incoming: Option<&str>,
    rates: FeeEstimate,
) -> Result<(Plan, &'static str, u8)> {
    let path = verify_output(w, source, c, &point)?;
    let (to, title) = c.destination(w, destination)?;
    let mut other = incoming.map(Psqt::from_base64).transpose()?;
    let rate = if let Some(p) = &mut other {
        ensure!(
            p.domain == w.domain()
                && p.tx.inputs == [point]
                && p.inputs.len() == 1
                && p.tx.outputs.len() == 1
                && p.outputs.len() == 1,
            "The PSQT must spend only this deposit on this network and have one payout."
        );
        let entry = &mut p.inputs[0];
        ensure!(
            entry.sighash == SighashFlag::All.to_u8()
                && entry
                    .auths
                    .iter()
                    .all(|a| a.sighash_flag == SighashFlag::All.to_u8()),
            "Every signer must commit to every input and output."
        );
        ensure!(
            !entry.auths.is_empty() && entry.auths.len() < usize::from(path.required),
            "Provide an incomplete PSQT with prior signatures."
        );
        // Foreign key paths are not needed. They cannot select local keys.
        entry.hints.clear();
        p.outputs[0].hint = None;
        let fee = entry
            .spent
            .value()
            .checked_sub(p.tx.outputs[0].value())
            .context("Invalid payout value.")?;
        let size = p.final_size().context("Missing signing policy.")?;
        let rate = fee.checked_mul(1000).context("Invalid fee.")? / u64::try_from(size)?;
        ensure!(
            rate >= rates.min_relay && rate <= rates.next.saturating_mul(2),
            "The fee is outside the current relay and review range. Start a fresh withdrawal."
        );
        rate
    } else {
        rates.next
    };
    let mut plan = w.plan_contract_spend(&point, path.branch, to, rate)?;
    if to == c.commitment {
        ensure!(
            plan.psqt.tx.outputs[0].value() >= minimum_deposit(w, c, rate)?,
            "Restarting would leave too little to withdraw. Use the withdrawal option instead."
        );
    }
    if let Some(p) = other {
        plan.psqt
            .combine(&p)
            .context("The PSQT differs from your chosen payout, deposit or fee.")?;
        let review = w.review_psqt(&plan.psqt)?;
        ensure!(
            review.own_inputs == [0]
                && review.mismatched_inputs.is_empty()
                && review.signable_inputs == [0],
            "This wallet already signed or cannot approve the deposit."
        );
        ensure!(
            review.summary.inputs[0]
                .signers
                .iter()
                .all(|(_, s)| *s == SignerState::Complete),
            "A participant's signature is incomplete or invalid."
        );
    }
    ensure!(
        plan.own_signatures == 1,
        "Use one independent signing wallet per participant."
    );
    Ok((plan, title, path.required))
}

fn sign_partial(
    w: &Wallet,
    source: &dyn ChainSource,
    c: &Contract,
    mut plan: Plan,
) -> Result<String> {
    let point = plan.psqt.tx.inputs[0];
    let path = verify_output(w, source, c, &point)?;
    ensure!(
        usize::from(path.required) > plan.psqt.inputs[0].auths.len() + 1,
        "The final signature requires the send review."
    );
    ensure!(
        plan.fee <= w.settings().fee_ceiling,
        "The fee exceeds your current ceiling."
    );
    let report = w.sign_psqt(
        &mut plan.psqt,
        &SignOptions {
            source: Some(source),
            ..Default::default()
        },
    )?;
    ensure!(
        report.signed == 1 && report.unverified_inputs.is_empty(),
        "Could not verify the local signature."
    );
    plan.psqt.inputs[0].hints.clear();
    plan.psqt.outputs[0].hint = None;
    Ok(plan.psqt.to_base64())
}

// The local node can be fully caught up with zero peers and only genesis.
// Require a connected current tip as well as the wallet's own verified scan.
fn mainnet_ready(info: &Value, height: u64, hash: &Hash32, timestamp: u64, now: u64) -> bool {
    info["network"] == Network::Mainnet.as_str()
        && info["synced"] == true
        && info["peers"].as_u64().is_some_and(|n| n > 0)
        && height > 0
        && info["height"] == height
        && info["tip"] == hex::encode(hash)
        && now.saturating_sub(timestamp) <= 30 * qubiqoin_core::difficulty::TARGET_SPACING
        && timestamp <= now.saturating_add(qubiqoin_core::params::MAX_FUTURE_DRIFT)
}

fn check_node(w: &Wallet, source: &NodeSource) -> Result<()> {
    ensure!(
        source.mode() == Mode::LocalFullNode,
        "Contract payments require Full DNA."
    );
    let tip = source.tip()?;
    ensure!(
        w.state()
            .scan
            .recent
            .last()
            .is_some_and(|r| r.height == tip.height && r.hash == tip.hash),
        "Your chain changed. Sync and try again."
    );
    if w.network() == Network::Mainnet {
        let header = source
            .header(tip.height)?
            .context("Missing verified mainnet header.")?;
        ensure!(
            mainnet_ready(
                &source.info()?,
                tip.height,
                &tip.hash,
                header.timestamp,
                qubiqoin_core::now()
            ),
            "Use a connected and synced Full DNA node. Check your clock and try again."
        );
    }
    Ok(())
}

// Run immediately before signing and after the final rescan. In particular,
// a deposit into a vault whose lock opened during signing must be reviewed
// again even though the transaction itself would still pass consensus.
pub(crate) fn check_at_sign(
    app: &App,
    session: &Session,
    source: &NodeSource,
    pending: &PendingPlan,
) -> Result<()> {
    signing_wallet(app, session)?;
    check_node(&session.wallet, source)?;
    check_review(session, source, pending)?;
    if pending.summary["detail"]["single_owner_lock"] == true {
        let [point] = pending.plan.psqt.tx.inputs.as_slice() else {
            bail!("Select one confirmed deposit.")
        };
        require_manual_return(app, &session.wallet, point)?;
    }
    Ok(())
}

fn check_review(session: &Session, source: &dyn ChainSource, pending: &PendingPlan) -> Result<()> {
    let w = &session.wallet;
    let d = &pending.summary["detail"];
    let plan = &pending.plan;
    ensure!(
        d["contract_wallet"] == session.id
            && d["contract_network"] == w.network().as_str()
            && plan.psqt.domain == w.domain(),
        "The wallet or network changed. Review again."
    );
    let address = Address::decode_for(
        w.network(),
        d["contract_address"]
            .as_str()
            .context("Missing contract address.")?,
    )?;
    let c = Contract::parse(w, &w.export_descriptor(&address.commitment)?)?;
    c.saved(w)?;
    let out = plan
        .psqt
        .tx
        .outputs
        .first()
        .context("Missing contract payment.")?;
    let to = out.commitment().context("Missing contract destination.")?;
    ensure!(
        d["address"] == address_of(w.network(), to)
            && d["amount"] == out.value()
            && plan.fee <= w.settings().fee_ceiling,
        "Check the payment and fee ceiling again."
    );
    let rates = source.fee_estimate()?;
    ensure!(
        rates.min_relay > 0
            && rates.next >= rates.min_relay
            && plan.fee >= fee_for(plan.size, rates.min_relay),
        "The relay fee changed. Review again."
    );
    if d["required"].is_null() {
        ensure!(!c.exchange_deposit(w), "This deposit is for recovery only.");
        c.check_funding(w)?;
        ensure!(*to == c.commitment, "The deposit address changed.");
    } else {
        let [point] = plan.psqt.tx.inputs.as_slice() else {
            bail!("Select one confirmed deposit.")
        };
        let path = verify_output(w, source, &c, point)?;
        ensure!(
            (d["single_owner_lock"] == true) == c.owner_return_at().is_some(),
            "Check the original deposit policy again."
        );
        if c.exchange_deposit(w) || d["owner_return"] == true {
            ensure!(
                c.owner_return_at().is_some() && *to == payment_key(c.own)? && path.required == 1,
                "Check the original deposit owner again."
            );
        }
        ensure!(
            d["required"] == path.required
                && plan.psqt.inputs[0].branch == path.branch
                && plan.psqt.tx.outputs.len() == 1,
            "The spending rule changed."
        );
    }
    if *to == c.commitment {
        ensure!(
            out.value() >= minimum_deposit(w, &c, rates.next)?,
            "The fee changed. Review the minimum deposit again."
        );
    }
    Ok(())
}

pub(crate) fn prepare(
    session: &mut Session,
    source: Option<&NodeSource>,
) -> Result<(NodeSource, FeeEstimate)> {
    let source = source.context("Start Full DNA first.")?;
    ensure!(
        source.mode() == Mode::LocalFullNode,
        "Use Full DNA to verify contract transactions."
    );
    source.refresh()?;
    session.wallet.sync(source)?;
    check_node(&session.wallet, source)?;
    spend::prepare(session, source);
    let rates = source.fee_estimate()?;
    ensure!(
        rates.min_relay > 0 && rates.next >= rates.min_relay,
        "Your DNA returned an invalid fee estimate."
    );
    Ok((source.clone(), rates))
}

fn review(
    app: &App,
    session: &Session,
    source: &dyn ChainSource,
    c: &Contract,
    plan: Plan,
    title: &str,
    required: Option<u8>,
) -> Result<Value> {
    let out = &plan.psqt.tx.outputs[0];
    let address = address_of(
        session.wallet.network(),
        out.commitment().context("Missing payment address.")?,
    );
    let value = out.value();
    let check = session
        .wallet
        .check_payment(&address, value, plan.fee, source)?;
    let id = hex::encode(rand::random::<[u8; 16]>());
    let previous = plan.psqt.inputs[0].auths.len();
    let owner_return = required == Some(1)
        && c.owner_return_at().is_some()
        && out.commitment() == Some(&payment_key(c.own)?);
    let note = match required {
        Some(1) if owner_return => format!(
            "Return deposit {} to this wallet’s original signing key. Check the payout and network fee.",
            format_outpoint(&plan.psqt.tx.inputs[0])
        ),
        Some(total) => format!(
            "{} Deposit {}. {} of {total} signatures already verified. Check the full payout address and amount.",
            c.rule,
            format_outpoint(&plan.psqt.tx.inputs[0]),
            previous
        ),
        None => format!(
            "{} Check the contract address against the descriptor backed up by every participant.",
            c.rule
        ),
    };
    let mut summary = spend::summary(
        app,
        PlanKind::Payment,
        &plan,
        title.into(),
        json!({
            "address":address,"amount":value,"total":value + plan.fee, "contract":true,
            "contract_note":note, "previous":previous, "required":required,
            "contract_address":address_of(session.wallet.network(), &c.commitment),
            "contract_network":session.wallet.network().as_str(),
            "contract_wallet":session.id,
            "owner_return":owner_return,
            "single_owner_lock":required.is_some() && c.owner_return_at().is_some(),
        }),
        &check.warnings,
    );
    summary["id"] = json!(id);
    summary["needs_acknowledgement"] = json!(true);
    // The guard knows the contract is tracked. Clarify that tracking an
    // address does not mean this wallet can spend from it at will.
    if check.commitment == c.commitment
        && let Some(warnings) = summary["guard"]["warnings"].as_array_mut()
        && let Some(warning) = warnings.iter_mut().find(|w| w["code"] == "own_address")
    {
        warning["title"] = json!("This wallet participates in the contract");
        warning["text"] = json!(c.rule);
    }
    let mut slot = app.plan.lock();
    ensure!(
        slot.is_none() && !app.signing.is_active(),
        "Finish or discard your current send review first."
    );
    if required.is_some_and(|n| previous + 1 < usize::from(n)) {
        summary["partial"] = json!(true);
        *app.plan_signature.lock() = Some(SignatureReview {
            id,
            wallet: session.id.clone(),
            created: Instant::now(),
            descriptor: c.descriptor.encode(session.wallet.network()),
            plan,
        });
    } else {
        *app.plan_signature.lock() = None;
        app.signing.reset();
        *slot = Some(PendingPlan {
            id,
            kind: PlanKind::Payment,
            plan,
            summary: summary.clone(),
            paid_name: None,
            danger: true,
            job: None,
        });
    }
    Ok(summary)
}

fn signing_wallet(app: &App, session: &Session) -> Result<()> {
    ensure!(
        app.launched
            && app.network == session.wallet.network()
            && matches!(app.network, Network::Devnet | Network::Mainnet),
        "Open a wallet on the active network."
    );
    ensure!(
        !session.wallet.is_locked() && !session.wallet.is_watch_only(),
        "Open a signing wallet first."
    );
    Ok(())
}

fn process(
    app: &App,
    session: &mut Session,
    source: Option<&NodeSource>,
    action: Action,
) -> Result<Value> {
    signing_wallet(app, session)?;
    ensure!(
        !app.signing.is_active(),
        "Finish the current transaction first."
    );
    let w = &mut session.wallet;
    match action {
        Action::Key {} => {
            let key = w.new_contract_key()?;
            let address = address_of(w.network(), &payment_key(key.key_id)?);
            w.set_label(&reservation(&address), "reserved");
            w.set_label(&address, "Contract key");
            w.save()?;
            Ok(json!({"key":hex::encode(key.key_id), "path":key.path.to_string()}))
        }
        Action::Preview { template } => {
            let c = Contract::parse(w, &template.build()?.encode(w.network()))?;
            c.check_funding(w)?;
            c.details(w)
        }
        Action::Inspect { descriptor } => Contract::parse(w, &descriptor)?.details(w),
        Action::Save {
            descriptor,
            backed_up,
        } => {
            ensure!(backed_up, BACKUP);
            let c = Contract::parse(w, &descriptor)?;
            let label = if c.exchange_deposit(w) {
                EXCHANGE_LABEL
            } else {
                c.kind
            };
            let commitment = w.import_descriptor(&descriptor, label, Some(0))?;
            w.confirm_descriptor_backup(&commitment)?;
            w.save()?;
            c.details(w)
        }
        Action::Fund { descriptor, amount } => {
            ensure!(
                !amount.contains(','),
                "Use digits and a decimal point for the deposit."
            );
            let value = amount::parse(&amount).map_err(|e| anyhow::anyhow!("{e}"))?;
            let (source, rates) = prepare(session, source)?;
            let c = Contract::parse(&session.wallet, &descriptor)?;
            ensure!(
                !c.exchange_deposit(&session.wallet),
                "This Exchanger deposit is for recovery only."
            );
            let plan = fund(&mut session.wallet, &c, value, rates.next)?;
            review(
                app,
                session,
                &source,
                &c,
                plan,
                &format!("Fund {}", c.kind),
                None,
            )
        }
        Action::Spend {
            descriptor,
            outpoint,
            destination,
            psqt,
        } => {
            let point = parse_outpoint(&outpoint).context("Select a deposit.")?;
            let (source, rates) = prepare(session, source)?;
            let c = Contract::parse(&session.wallet, &descriptor)?;
            if c.owner_return_at().is_some() {
                require_manual_return(app, &session.wallet, &point)?;
            }
            let (plan, title, required) = withdrawal(
                &mut session.wallet,
                &source,
                &c,
                point,
                &destination,
                psqt.as_deref(),
                rates,
            )?;
            review(app, session, &source, &c, plan, title, Some(required))
        }
        Action::Share { id, acknowledged } => {
            ensure!(acknowledged, "Check the payout before signing.");
            ensure!(
                app.plan.lock().is_none(),
                "Finish your current send review first."
            );
            let saved = app
                .plan_signature
                .lock()
                .take_if(|r| r.id == id && r.wallet == session.id)
                .filter(SignatureReview::valid)
                .context("Review this transaction again. The approval has expired or changed.")?;
            let (source, _) = prepare(session, source)?;
            let c = Contract::parse(&session.wallet, &saved.descriptor)?;
            let psqt = sign_partial(&session.wallet, &source, &c, saved.plan)?;
            Ok(json!({"psqt":psqt}))
        }
        Action::Discard { id } => {
            app.plan_signature
                .lock()
                .take_if(|r| r.id == id && r.wallet == session.id);
            Ok(json!({"ok":true}))
        }
    }
}

fn bad(e: anyhow::Error) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}

pub(crate) async fn handle(
    State(app): State<Arc<App>>,
    Path(op): Path<String>,
    Json(request): Json<Request>,
) -> Response {
    let need_node = matches!(op.as_str(), "fund" | "spend" | "share");
    with_wallet(&app, need_node, move |app, session, source| {
        if request.wallet != session.id {
            return Err((
                StatusCode::CONFLICT,
                "The active wallet has changed. Review again.".into(),
            ));
        }
        let action: Action = serde_json::from_value(json!({(op):request.args})).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                "Check the contract fields and try again.".into(),
            )
        })?;
        process(app, session, source, action).map_err(bad)
    })
    .await
}

pub(crate) async fn list(State(app): State<Arc<App>>) -> Response {
    with_wallet(&app, false, |app, session, _| {
        signing_wallet(app, session).map_err(bad)?;
        let w = &session.wallet;
        let contracts = w
            .contracts()
            .iter()
            .filter_map(|r| {
                let c = Contract::parse(w, &r.descriptor).ok()?;
                Some(c.details_with_tracking(w, Some(app)))
            })
            .collect::<Result<Vec<_>>>()
            .map_err(bad)?;
        Ok(json!({"wallet":session.id,"next_height":w.next_height(),"contracts":contracts}))
    })
    .await
}

#[cfg(test)]
#[path = "../../../crates/qubiqoin-wallet-core/tests/common/mod.rs"]
pub(crate) mod common;
#[cfg(test)]
#[path = "plans_tests.rs"]
mod tests;

#[test]
fn owner_return_requires_this_wallet_and_an_exact_single_key_time_lock() -> Result<()> {
    let mut w = common::wallet(0);
    let owner = w.new_contract_key()?.key_id;
    let unlock = 1_802_776_153;
    let descriptor = Descriptor::Timelock {
        lock: Lock::Time(unlock),
        k: 1,
        keys: vec![owner],
    }
    .encode(w.network());
    let commitment = w.import_descriptor(&descriptor, EXCHANGE_LABEL, None)?;
    let c = Contract::parse(&w, &descriptor)?;
    assert!(c.saved(&w).is_err());
    w.confirm_descriptor_backup(&commitment)?;
    c.saved(&w)?;
    let details = c.details(&w)?;
    assert_eq!(details["owner_return_at"], unlock);
    assert_eq!(details["exchange_deposit"], true);
    assert!(details["funding_blocked"].is_string());
    assert_eq!(c.destination(&w, OWNER_RETURN)?.0, payment_key(owner)?);
    let other = address_of(w.network(), &[0xab; 32]);
    assert!(c.destination(&w, &other).is_err());
    assert!(c.destination(&w, "return_to_owner ").is_err());
    assert!(Contract::parse(&common::wallet(1), &descriptor).is_err());

    for d in [
        Descriptor::Timelock {
            lock: Lock::Height(42),
            k: 1,
            keys: vec![owner],
        },
        Descriptor::Timelock {
            lock: Lock::Time(unlock),
            k: 2,
            keys: {
                let mut keys = vec![owner, [0xad; 32]];
                keys.sort();
                keys
            },
        },
    ] {
        let other_contract = Contract::parse(&w, &d.encode(w.network()))?;
        assert!(other_contract.owner_return_at().is_none());
        assert!(other_contract.destination(&w, OWNER_RETURN).is_err());
        assert!(other_contract.destination(&w, &other).is_ok());
    }
    Ok(())
}
