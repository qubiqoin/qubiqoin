//! A review is an expiring, single-use reference to an unsigned native plan.
//! No transaction bytes, signing flags or change outputs come from the UI.

use crate::{
    Args, Lease, Recipient, Result,
    addresses::{self, Funding},
    wallet::Session,
};
use qubiqoin_client::{
    ClientOptions, Mode, NameLevel, NodeClient, NodeOutcome, NodeSource, NodeSourceOptions,
    SyncStatus, Verification,
    amount::{format_qbq, parse_qbq},
    change, express,
};
use qubiqoin_core::{
    Hash32, Network,
    address::Address,
    consensus::Utxo,
    names::is_valid_name,
    reward::Payout,
    tx::{OutPoint, Transaction, TxOut},
    types::{Block, BlockHeader},
};
use qubiqoin_wallet_core::{
    ChainSource, ChainTip, FeeEstimate, NameInfo, Plan, SignOptions, SourceError, VerifiedTx,
    Wallet, WalletError,
    chain::SourceResult,
    guard::{self, Warning},
    send::{fee_for, max_pay_outputs},
};
use rand_core::{OsRng, RngCore};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{Duration, Instant},
};

const MAINNET: &str = "https://api.qubiqoin.com";
const BACKUP: &str = "Confirm your recovery phrase backup before sending QBQ.";
const STALE: &str = "The verified mainnet tip is stale. Check your clock and sync again.";
// The mainnet target is one block per minute. A node replaying an old,
// valid prefix must not authorize a payment even on a wallet's first sync.
const MAX_TIP_AGE: u64 = 30 * qubiqoin_core::difficulty::TARGET_SPACING;
const NODE: &str = "Could not verify the chain. Check the node URL, network and connection.";
const EXPIRED: &str = "Review expired or changed. Review the payment again.";
const SAVE: &str = "Could not save the encrypted wallet. Check available storage and sync again.";
const TTL: Duration = Duration::from_secs(120);
const BATCH_TTL: Duration = Duration::from_secs(20 * 60);

pub(super) struct Review {
    id: String,
    wallet_id: Hash32,
    anchor: ChainTip,
    created: Instant,
    ttl: Duration,
    express_rate: Option<u64>,
    reviewed_tier: Option<u64>,
    funding: Funding,
    invoice_expires: u64,
    node: String,
    plan: Plan,
    names: Vec<(String, Hash32)>,
}

impl Review {
    fn check(&self, id: &str) -> Result<()> {
        if self.id != id || self.created.elapsed() >= self.ttl {
            return Err(EXPIRED.into());
        }
        check_invoice(self.invoice_expires)
    }
}

fn check_invoice(expires: u64) -> Result<()> {
    if expires != 0 && expires <= qubiqoin_core::now() {
        return Err("This invoice has expired. Request a new one.".into());
    }
    Ok(())
}

fn ordinary_payment(plan: &Plan) -> bool {
    use qubiqoin_core::{policy::Policy, sighash::SighashFlag};
    let tx = &plan.psqt.tx;
    !tx.inputs.is_empty()
        && plan.psqt.inputs.len() == tx.inputs.len()
        && (1..=qubiqoin_client::express::MAX_RECIPIENTS + 1).contains(&tx.outputs.len())
        && tx.outputs.iter().all(|o| matches!(o, TxOut::Pay { .. }))
        && plan.psqt.inputs.iter().all(|i| {
            let TxOut::Pay { commitment, .. } = &i.spent else {
                return false;
            };
            let Ok(policy) = Policy::decode(&i.policy) else {
                return false;
            };
            let Some(owner) = policy.branch(0).and_then(|b| b.keys.first()) else {
                return false;
            };
            i.branch == 0
                && i.preimage.is_none()
                && i.sighash == SighashFlag::All.to_u8()
                && Policy::single(*owner)
                    .is_ok_and(|p| p == policy && p.commitment() == *commitment)
        })
}

fn check_mobile_fee(rate: u64, size: usize, fee: u64) -> Result<()> {
    if rate < 1_000 && fee != fee_for(size, rate) {
        return Err("Change would be too small to return. Adjust the amount or select another address to keep this rate.".into());
    }
    Ok(())
}

fn tier_rate(name: &str) -> Result<u64> {
    match name {
        "economy" => Ok(1),
        "standard" => Ok(10),
        "compatible" => Ok(1_000),
        _ => Err("Select a payment fee.".into()),
    }
}

fn check_tier(policy: &Value, rate: u64, size: usize) -> Result<()> {
    if rate == 1_000 {
        if policy["min_relay"] != 1_000 || policy["dust_threshold"] != 37_156 {
            return Err("Unexpected relay policy. Verify your node and review again.".into());
        }
        return Ok(());
    }
    qubiqoin_wallet_core::relay::AdaptiveRelay::check_discount(policy, size, rate)
        .map_err(String::from)
}

fn check_express(rate: u64, fee: &qubiqoin_client::FeeInfo) -> Result<()> {
    if express::rate(fee.six, fee.next, fee.min_relay) != Some(rate) {
        return Err("The Express fee changed. Review the payment again.".into());
    }
    Ok(())
}

pub(super) fn endpoint(network: Network, raw: &str) -> Result<&str> {
    let url = match (network, raw.trim()) {
        (Network::Mainnet, "") => MAINNET,
        (Network::Mainnet | Network::Devnet, url) => url,
        _ => return Err("Unsupported wallet network.".into()),
    };
    if !url.starts_with("https://") && !(network == Network::Devnet && url.starts_with("http://")) {
        return Err("Enter a full HTTPS node URL. Devnet also accepts HTTP.".into());
    }
    Ok(url)
}

fn check_tip_time(timestamp: u64, now: u64) -> Result<()> {
    if now.saturating_sub(timestamp) > MAX_TIP_AGE
        || timestamp > now.saturating_add(qubiqoin_core::params::MAX_FUTURE_DRIFT)
    {
        return Err(STALE.into());
    }
    Ok(())
}

fn check_agreement(status: &SyncStatus) -> Result<()> {
    // Only one explicitly selected endpoint is ever queried. A local cache,
    // a lighter fork, or a verified prefix of the advertised chain cannot pay.
    if status.agreeing != 1
        || status.usable != 1
        || !matches!(
            status.nodes.first().map(|n| &n.last),
            Some(NodeOutcome::Agrees | NodeOutcome::Adopted { .. })
        )
    {
        return Err(NODE.into());
    }
    Ok(())
}

fn live_tip(source: &NodeSource, status: &SyncStatus) -> Result<bool> {
    check_agreement(status)?;
    if source.network() != Network::Mainnet {
        return Ok(true);
    }
    let info = source.node_info().map_err(|_| NODE)?;
    let params = Network::Mainnet.params();
    if !info.synced
        || info.network != Network::Mainnet
        || info.genesis != params.genesis_hash()
        || info.chain_id != params.chain_id
        || info.height < status.tip.height
    {
        return Err(NODE.into());
    }
    if info.height > status.tip.height {
        return Ok(false);
    }
    if info.tip != status.tip.hash {
        return Err(NODE.into());
    }
    let header = source
        .verified_header(status.tip.height)
        .map_err(|_| NODE)?
        .ok_or(NODE)?;
    check_tip_time(header.timestamp, qubiqoin_core::now())?;
    Ok(true)
}

fn refresh(source: &NodeSource, lease: Lease<'_>) -> Result<SyncStatus> {
    // A new block may arrive while we validate the first batch of headers.
    // Resume boundedly, retaining only fully verified work in the cache.
    for _ in 0..3 {
        lease.check()?;
        let status = source.refresh().map_err(|_| NODE)?;
        if status.changed && status.agreeing == 0 && status.usable > 0 {
            continue;
        }
        if live_tip(source, &status)? {
            return Ok(status);
        }
    }
    Err(NODE.into())
}

pub(super) fn connect(
    root: &Path,
    network: Network,
    node: &str,
    lease: Lease<'_>,
) -> Result<NodeSource> {
    let url = endpoint(network, node)?;
    let options = NodeSourceOptions {
        header_file: Some(root.join(format!("headers-{}.dat", network.as_str()))),
        http: ClientOptions {
            connect_timeout: Duration::from_secs(5),
            timeout: Duration::from_secs(15),
            ..ClientOptions::default()
        },
        ..NodeSourceOptions::default()
    };
    let source = NodeSource::new(network, &[url.to_owned()], Mode::RemoteLight, options)
        .map_err(|_| "Check the node URL and local header file.")?;
    refresh(&source, lease)?;
    Ok(source)
}

// Wallet::sync drives a potentially long scan one header at a time. Stop
// at the next block boundary when Android backgrounds the application.
struct Scan<'a> {
    source: &'a dyn ChainSource,
    lease: Lease<'a>,
    initial: Option<RefCell<InitialFilters>>,
}

// Key look-ahead can expand on the first scan, requiring another pass from
// genesis. Keep small, verified filters across those passes only. Each filter
// is still hashed against its header by Wallet::sync on every use. Drop all
// of them before the next header refresh, including after a reorganisation.
#[derive(Default)]
struct InitialFilters {
    entries: BTreeMap<u64, Vec<u8>>,
    bytes: usize,
}

impl ChainSource for Scan<'_> {
    fn tip(&self) -> SourceResult<ChainTip> {
        self.lease.check().map_err(SourceError::Unavailable)?;
        self.source.tip()
    }
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        self.lease.check().map_err(SourceError::Unavailable)?;
        self.source.header(height)
    }
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        self.lease.check().map_err(SourceError::Unavailable)?;
        let Some(initial) = &self.initial else {
            return self.source.filter(height);
        };
        let mut cache = initial.borrow_mut();
        if let Some(bytes) = cache.entries.get(&height) {
            return Ok(Some(bytes.clone()));
        }
        let result = self.source.filter(height)?;
        if let Some(bytes) = &result
            && cache.entries.len() < 32_768
            && cache.bytes + bytes.len() <= 2 * 1024 * 1024
        {
            cache.bytes += bytes.len();
            cache.entries.insert(height, bytes.clone());
        }
        Ok(result)
    }
    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        self.lease.check().map_err(SourceError::Unavailable)?;
        self.source.block(height)
    }
    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>> {
        self.source.payouts(height)
    }
    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>> {
        self.lease.check().map_err(SourceError::Unavailable)?;
        self.source.name_record(name)
    }
    fn utxo(&self, point: &OutPoint) -> SourceResult<Option<Utxo>> {
        self.source.utxo(point)
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        self.source.fee_estimate()
    }
    fn submit_tx(&self, _tx: &Transaction) -> SourceResult<Hash32> {
        Err(SourceError::Rejected("Scanning is read-only.".into()))
    }
}

fn checked_name(raw: &str) -> Result<&str> {
    let name = raw.strip_prefix('@').unwrap_or(raw);
    if !is_valid_name(name.as_bytes()) {
        return Err("Enter a valid lowercase Q-ID.".into());
    }
    Ok(name)
}

fn resolve(source: &NodeSource, name: &str) -> Result<Hash32> {
    let record = source
        .resolve_name(name.as_bytes())
        .map_err(|_| "Could not verify the Q-ID.")?;
    let target = record
        .target
        .ok_or("This Q-ID has no active payment address.")?;
    if !record.expiry_derived
        || !matches!(
            record.level,
            Verification::Name(NameLevel::CurrentSinceRecord | NameLevel::FullScan)
        )
    {
        return Err("The current Q-ID record could not be verified.".into());
    }
    Ok(target)
}

pub(super) fn refresh_change(wallet: &mut Wallet, client: &NodeClient) {
    let allowed = change::eligible(wallet, client).unwrap_or_default();
    wallet.set_unconfirmed_change_allowlist(Some(allowed));
}

fn check_recipients(recipients: &[Recipient]) -> Result<()> {
    if !(1..=express::MAX_RECIPIENTS).contains(&recipients.len()) {
        return Err(format!(
            "Choose between 1 and {} recipients.",
            express::MAX_RECIPIENTS
        ));
    }
    // Each Q-ID requires a verified online lookup here and again on send.
    if recipients
        .iter()
        .filter(|row| row.address.trim().starts_with('@'))
        .count()
        > 32
    {
        return Err(
            "Use full addresses for larger batches. Up to 32 Q-IDs can be verified together."
                .into(),
        );
    }
    Ok(())
}

fn review(
    wallet: &mut Wallet,
    recipients: &[Recipient],
    node: &str,
    rate: u64,
    express: bool,
    source_address: &str,
    resolve_name: impl Fn(&str) -> Result<Hash32>,
) -> Result<(Review, Value)> {
    check_recipients(recipients)?;
    let selected = addresses::selected(wallet, source_address)?;
    let mut names = Vec::new();
    let mut warnings = BTreeSet::new();
    let mut destinations = BTreeSet::new();
    let paid: Vec<&str> = wallet
        .state()
        .paid_addresses
        .iter()
        .map(String::as_str)
        .collect();
    let settings = wallet.settings().guard.clone();
    let mut outputs = Vec::with_capacity(recipients.len());
    let mut rows = Vec::with_capacity(recipients.len());
    let mut sent = 0u64;
    for recipient in recipients {
        let amount =
            parse_qbq(&recipient.amount).map_err(|e| format!("Check the QBQ amount. {e}"))?;
        if amount < wallet.dust_threshold(rate) {
            return Err(format!(
                "The minimum payment at this fee rate is {} QBQ.",
                format_qbq(wallet.dust_threshold(rate))
            ));
        }
        let input = recipient.address.trim();
        let mut name = "";
        let address = if input.starts_with('@') {
            name = checked_name(input)?;
            let commitment = resolve_name(name)?;
            names.push((name.to_owned(), commitment));
            Address::new(wallet.network(), commitment).encode()
        } else {
            input.to_owned()
        };
        let report = guard::check_address(
            &address,
            wallet.network(),
            &|c| wallet.is_own_key_address(c),
            &paid,
            &[],
            &settings,
        )
        .map_err(|_| "Check the complete recipient address and checksum.")?;
        for warning in report.warnings {
            match warning {
                Warning::NetworkMismatch { .. } => {
                    return Err(format!(
                        "Use a {} address for this payment.",
                        wallet.network().as_str()
                    ));
                }
                Warning::AddressPoisoning { .. } => {
                    return Err(
                        "An address closely resembles a previous recipient. Check every character."
                            .into(),
                    );
                }
                Warning::OwnAddress => {
                    warnings.insert("One of the addresses belongs to this wallet.");
                }
                Warning::NeverSeenBefore => {
                    warnings.insert("Check the full address of each new recipient.");
                }
                _ => {}
            }
        }
        if !destinations.insert(report.commitment) {
            return Err(
                "The same destination appeared twice. Combine its amounts and review again.".into(),
            );
        }
        sent = sent
            .checked_add(amount)
            .ok_or("Payment total is too large.")?;
        outputs.push((report.commitment, amount));
        rows.push(json!({"address":report.address, "amount":format_qbq(amount), "name":name}));
    }
    let plan = addresses::plan(wallet, selected, &outputs, sent, rate).map_err(|e| match e {
        WalletError::InsufficientFunds { .. } if selected.is_some() => {
            "Insufficient available QBQ at the selected address for these payments and their fee. Choose another address or Auto.".to_owned()
        }
        WalletError::InsufficientFunds { .. } => {
            "Insufficient available QBQ for these payments and their fee.".to_owned()
        }
        WalletError::FeeAboveCeiling { .. } => "The fee exceeds the wallet limit.".to_owned(),
        WalletError::Invalid(_) => {
            "Check the batch size and available inputs. Try fewer recipients.".to_owned()
        }
        _ => "The wallet could not plan this payment.".to_owned(),
    })?;
    let tx = &plan.psqt.tx;
    let funding = Funding::bind(wallet, selected, &tx.inputs)?;
    if tx.outputs.len() > max_pay_outputs(tx.inputs.len()) {
        return Err("The transaction is too large. Try fewer recipients.".into());
    }
    // Core can add a sub-dust remainder to a regular network fee. Express
    // is strictly capped at the quoted rate, including that remainder.
    if express && (rate > express::MAX_RATE || plan.fee > fee_for(plan.size, rate)) {
        return Err("Change would raise the fee above the Express quote. Adjust the amount or use the standard fee.".into());
    }
    let uses_change = tx
        .inputs
        .iter()
        .any(|input| !wallet.state().outputs.contains_key(input));
    for warning in guard::check_amount(sent, plan.fee, wallet.spendable_balance(), &settings) {
        match warning {
            Warning::HighFee { .. } => {
                warnings.insert("The fee exceeds 1% of the payment.");
            }
            Warning::WholeBalance => {
                warnings.insert("This payment uses the entire available balance.");
            }
            _ => {}
        }
    }
    let mut token = [0; 32];
    OsRng
        .try_fill_bytes(&mut token)
        .map_err(|_| "Secure randomness unavailable.")?;
    let id = hex::encode(token);
    let tip = wallet.state().scan.recent.last().ok_or(NODE)?;
    let ttl = if recipients.len() > 16 {
        BATCH_TTL
    } else {
        TTL
    };
    let result = json!({
        "reviewId": id, "recipients": rows, "fee": format_qbq(plan.fee),
        "sent": format_qbq(sent), "debit": format_qbq(sent + plan.fee),
        "bytes": plan.size, "warnings": warnings,
        "express": express, "feeRate": rate, "usesPendingChange": uses_change,
        "sourceAddress": funding.source(wallet.network()),
        "sourceAddresses": funding.sources(wallet.network()),
        "reviewSeconds": ttl.as_secs(),
    });
    Ok((
        Review {
            id,
            wallet_id: wallet.wallet_id(),
            anchor: ChainTip {
                height: tip.height,
                hash: tip.hash,
            },
            node: node.into(),
            created: Instant::now(),
            ttl,
            express_rate: express.then_some(rate),
            reviewed_tier: None,
            funding,
            invoice_expires: 0,
            plan,
            names,
        },
        result,
    ))
}

fn submit(
    wallet: &mut Wallet,
    mut review: Review,
    id: &str,
    source: &dyn ChainSource,
    lease: Lease<'_>,
    check_live: impl Fn(&mut Wallet, &[OutPoint]) -> Result<()>,
) -> Result<Value> {
    if review.wallet_id != wallet.wallet_id() {
        return Err(EXPIRED.into());
    }
    lease.check()?;
    review.check(id)?;
    let anchor = source
        .header(review.anchor.height)
        .map_err(|_| NODE)?
        .ok_or(EXPIRED)?;
    if anchor.hash() != review.anchor.hash {
        return Err("The chain changed after the review. Review the payment again.".into());
    }
    let recheck = |wallet: &mut Wallet, inputs: &[OutPoint]| -> Result<()> {
        check_live(wallet, inputs)?;
        review.funding.check(wallet, inputs)
    };
    recheck(wallet, &review.plan.psqt.tx.inputs)?;
    lease.check()?;
    review.check(id)?;
    let plan = &mut review.plan;
    let txid = plan.psqt.txid();
    let opts = SignOptions {
        source: Some(source),
        ..SignOptions::default()
    };
    wallet
        .sign_psqt(&mut plan.psqt, &opts)
        .map_err(|_| "Signing failed. Review the payment again.")?;
    let signed = wallet
        .finalize_psqt(&mut plan.psqt, source, Some(plan.fee_ceiling))
        .map_err(|_| "Transaction validation failed. Sync and review again.")?;
    if signed.txid() != txid || signed.size() != plan.size || signed.fee() != plan.fee {
        return Err("The signed transaction differs from the review.".into());
    }
    recheck(wallet, &signed.tx().inputs)?;
    review.check(id)?;
    deliver(
        wallet,
        signed,
        || {
            lease.check()?;
            review.check(id)
        },
        |tx| source.submit_tx(tx),
    )
}

fn deliver(
    wallet: &mut Wallet,
    signed: VerifiedTx,
    check: impl Fn() -> Result<()>,
    broadcast: impl FnOnce(&Transaction) -> SourceResult<Hash32>,
) -> Result<Value> {
    check()?;
    let txid = signed.txid();
    let tx = signed.tx().clone();
    let committed = wallet.commit(signed);
    // Reserve inputs durably before making any submission. A lost reply
    // must never expose the same coins to a second payment.
    if wallet.save().is_err() {
        wallet.uncommit(&committed);
        return Err(SAVE.into());
    }
    if let Err(e) = check() {
        wallet.uncommit(&committed);
        wallet.save().map_err(|_| SAVE)?;
        return Err(e);
    }
    let submission = match broadcast(&tx) {
        Ok(reply) if reply == txid => "accepted",
        Err(SourceError::Rejected(_)) => {
            wallet.uncommit(&committed);
            wallet.save().map_err(|_| SAVE)?;
            return Err("The node rejected this transaction. Sync and review again.".into());
        }
        Ok(_) | Err(SourceError::Unavailable(_)) => "unknown",
    };
    Ok(json!({"txid": hex::encode(txid), "submission": submission}))
}

pub(super) fn prepare(session: &mut Session, op: &str, args: &Args) -> Result<(Network, String)> {
    let network = session.wallet.network();
    if matches!(op, "review" | "send") && !session.backup_confirmed() {
        return Err(BACKUP.into());
    }
    let endpoint = if op == "send" {
        let old = session.review.as_ref().ok_or(EXPIRED)?;
        old.check(&args.review_id)?;
        if !args.source_address.is_empty() && args.source_address != old.funding.source(network) {
            return Err(EXPIRED.into());
        }
        session.authenticate(&args.password)?;
        &old.node
    } else {
        session.review = None;
        &args.node
    };
    if op == "resolve" {
        checked_name(&args.name)?;
    }
    if op == "review" {
        check_invoice(args.invoice_expires)?;
        check_recipients(&args.recipients)?;
        addresses::selected(&session.wallet, &args.source_address)?;
    }
    Ok((network, endpoint.clone()))
}

pub(super) fn run(
    session: &mut Session,
    op: &str,
    args: &Args,
    lease: Lease<'_>,
    source: NodeSource,
) -> Result<Value> {
    let wallet = &mut session.wallet;
    let network = wallet.network();
    lease.check()?;
    let mut status = source.status().map_err(|_| NODE)?;
    check_agreement(&status)?;
    let url = status.nodes.first().ok_or(NODE)?.url.clone();
    session.pool.retain_node(&url);
    let approved = session.review.take();
    if op == "resolve" {
        let name = checked_name(&args.name)?;
        let address = Address::new(network, resolve(&source, name)?).encode();
        return Ok(
            json!({"name": name, "resolvedAddress": address, "lightNode": url, "verifiedTip": status.tip.height}),
        );
    }
    for pass in 0..2 {
        let scan = Scan {
            source: &source,
            lease,
            initial: (!wallet.state().scan.first_scan_done).then(RefCell::default),
        };
        let result = wallet.sync(&scan);
        drop(scan);
        wallet.save().map_err(|_| SAVE)?;
        result.map_err(|_| NODE)?;
        lease.check()?;
        if live_tip(&source, &status)? {
            break;
        }
        if pass == 1 {
            return Err(NODE.into());
        }
        status = refresh(&source, lease)?;
    }
    let height = status.tip.height;
    lease.check()?;
    let clients = source.clients().map_err(|_| NODE)?;
    let client = clients.first().ok_or(NODE)?;
    if matches!(op, "sync" | "review") {
        refresh_change(wallet, client);
        session.change_checked = Some(Instant::now());
        lease.check()?;
    }
    match op {
        "sync" => Ok(json!({"lightNode": url, "verifiedTip": height})),
        "review" => {
            // Bind planning to a single policy snapshot. A remote dust
            // suggestion must never redirect change into the network fee.
            let (rate, tier_policy) = if !args.fee_tier.is_empty() {
                if args.express {
                    return Err("Select a single fee option.".into());
                }
                let rate = tier_rate(&args.fee_tier)?;
                let policy = client.payment_policy().map_err(|_| NODE)?;
                (rate, Some(policy))
            } else {
                let fee = client
                    .fee()
                    .map_err(|_| "Could not obtain a fee estimate.")?;
                let rate = if args.express {
                    express::rate(fee.six, fee.next, fee.min_relay).ok_or(
                        "Express is unavailable within its fee limit. Review the standard fee.",
                    )?
                } else {
                    fee.six.max(fee.min_relay).max(1_000)
                };
                (rate, None)
            };
            wallet.set_node_dust_threshold(37_156);
            let (mut plan, mut result) = review(
                wallet,
                &args.recipients,
                &url,
                rate,
                args.express,
                &args.source_address,
                |name| {
                    lease.check()?;
                    resolve(&source, name)
                },
            )?;
            if let Some(policy) = tier_policy {
                check_tier(&policy, rate, plan.plan.size)?;
                if rate < 1_000 && !ordinary_payment(&plan.plan) {
                    return Err("This input requires Compatible. Review the higher fee or choose another address.".into());
                }
                check_mobile_fee(rate, plan.plan.size, plan.plan.fee)?;
                plan.reviewed_tier = Some(rate);
                result["feeTier"] = json!(args.fee_tier);
                let extra = plan.plan.fee.saturating_sub(fee_for(plan.plan.size, rate));
                if extra > 0 {
                    result["feeRemainder"] = json!(format_qbq(extra));
                }
            }
            check_invoice(args.invoice_expires)?;
            plan.invoice_expires = args.invoice_expires;
            result["invoiceExpires"] = json!(args.invoice_expires);
            result["lightNode"] = json!(url);
            result["verifiedTip"] = json!(height);
            session.review = Some(plan);
            Ok(result)
        }
        "send" => {
            let plan = approved.ok_or(EXPIRED)?;
            let express_rate = plan.express_rate;
            let tier = plan.reviewed_tier;
            let bytes = plan.plan.size;
            for (name, target) in &plan.names {
                lease.check()?;
                plan.check(&args.review_id)?;
                if resolve(&source, name)? != *target {
                    return Err("The Q-ID destination changed. Review again.".into());
                }
            }
            let reply = submit(
                wallet,
                plan,
                &args.review_id,
                &source,
                lease,
                |wallet, inputs| {
                    lease.check()?;
                    if let Some(rate) = tier {
                        let policy = client.payment_policy().map_err(|_| NODE)?;
                        check_tier(&policy, rate, bytes)?;
                    }
                    if let Some(rate) = express_rate {
                        let fee = client
                            .fee()
                            .map_err(|_| "Could not recheck the Express fee.")?;
                        check_express(rate, &fee)?;
                    }
                    let status = source.status().map_err(|_| NODE)?;
                    if !live_tip(&source, &status)? {
                        return Err(EXPIRED.into());
                    }
                    if inputs
                        .iter()
                        .any(|input| !wallet.state().outputs.contains_key(input))
                    {
                        refresh_change(wallet, client);
                    }
                    Ok(())
                },
            )?;
            // A failure after broadcast cannot undo a submitted transaction
            // and must never turn a successful send into a retry prompt.
            if reply["submission"] == "accepted" && lease.check().is_ok() {
                refresh_change(wallet, client);
                session.change_checked = Some(Instant::now());
            }
            Ok(reply)
        }
        _ => Err(crate::INVALID.into()),
    }
}

#[cfg(test)]
#[path = "mainnet_test.rs"]
mod mainnet_test;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, test_chain};
    use qubiqoin_crypto::kdf::Argon2Params;

    #[test]
    fn automatic_endpoint_and_tip_checks_fail_closed() {
        use qubiqoin_client::NodeStatus;
        assert_eq!(endpoint(Network::Mainnet, " ").unwrap(), MAINNET);
        assert_eq!(
            endpoint(Network::Mainnet, "https://custom.example").unwrap(),
            "https://custom.example"
        );
        assert!(endpoint(Network::Mainnet, "http://localhost").is_err());
        assert!(endpoint(Network::Devnet, "").is_err());
        assert!(endpoint(Network::Testnet, MAINNET).is_err());
        assert!(endpoint(Network::Devnet, "http://127.0.0.1:42334").is_ok());
        let now = qubiqoin_core::now();
        assert!(check_tip_time(now - MAX_TIP_AGE, now).is_ok());
        assert!(check_tip_time(now - MAX_TIP_AGE - 1, now).is_err());
        assert!(check_tip_time(now + qubiqoin_core::params::MAX_FUTURE_DRIFT + 1, now).is_err());
        let mut status = SyncStatus {
            tip: ChainTip {
                height: 1,
                hash: [1; 32],
            },
            verified_work: 1,
            changed: false,
            nodes: vec![NodeStatus {
                url: MAINNET.into(),
                dropped: None,
                last: NodeOutcome::Agrees,
            }],
            agreeing: 1,
            usable: 1,
        };
        assert!(check_agreement(&status).is_ok());
        status.agreeing = 0;
        assert!(check_agreement(&status).is_err());
        status.agreeing = 1;
        for last in [
            NodeOutcome::Behind,
            NodeOutcome::LighterFork,
            NodeOutcome::Unavailable("partial".into()),
            NodeOutcome::Dropped("bad".into()),
        ] {
            status.nodes[0].last = last;
            assert!(check_agreement(&status).is_err());
        }
    }

    #[test]
    fn malformed_recipient_and_wrong_network_are_rejected() {
        let mut wallet = test_chain::wallet_with_gap(27, 1);
        let recipient = |address, amount: &str| Recipient {
            address,
            amount: amount.into(),
        };
        let address = Address::new(Network::Devnet, [6; 32]).encode();
        let mut build =
            |rows: &[Recipient]| review(&mut wallet, rows, "", 1000, false, "", |_| unreachable!());
        assert!(build(&[]).is_err());
        assert!(build(&[recipient("not an address".into(), "1")]).is_err());
        assert!(
            build(&[recipient(
                Address::new(Network::Mainnet, [7; 32]).encode(),
                "1"
            )])
            .is_err()
        );
        assert!(build(&[recipient(address.clone(), "1e-8")]).is_err());
        assert!(build(&[recipient(address.clone(), "1.123456789")]).is_err());
        assert!(build(&[recipient(address.clone(), "0.00000001")]).is_err());
        assert!(build(&[recipient(address.clone(), "1"), recipient(address, "2")]).is_err());
        assert!(checked_name("@name").is_ok());
        assert!(checked_name("@@name").is_err());
    }

    #[test]
    fn batch_limits_are_checked_before_any_name_resolution() {
        let mut rows: Vec<_> = (0..=express::MAX_RECIPIENTS)
            .map(|i| Recipient {
                address: format!("row{i}"),
                amount: "0.001".into(),
            })
            .collect();
        assert!(check_recipients(&rows).is_err());
        rows.pop();
        assert!(check_recipients(&rows).is_ok());
        for row in rows.iter_mut().take(33) {
            row.address.insert(0, '@');
        }
        assert!(check_recipients(&rows).is_err());
        assert!(check_recipients(&rows[1..]).is_ok());
    }

    #[test]
    fn the_mobile_wallet_never_substitutes_a_more_expensive_fee() {
        let mut r = json!({"min_relay":1000, "dust_threshold":37156});
        assert!(check_tier(&r, tier_rate("economy").unwrap(), 37244).is_err());
        assert!(check_tier(&r, tier_rate("compatible").unwrap(), 37244).is_ok());
        assert!(tier_rate("custom").is_err());
        r["adaptive"] = json!({"version":1,"economy":1,"standard":10,"legacy":1000,
            "incremental":1000,"min_relay":1,"tier":"economy","used_bytes":0,
            "economy_limit_bytes":2058598,"standard_limit_bytes":4117196,"frame_bytes":4});
        assert!(check_tier(&r, 1, 37244).is_ok());
        assert!(check_mobile_fee(1, 37244, 38).is_ok());
        assert!(check_mobile_fee(1, 37244, 39).is_err());
        assert!(check_mobile_fee(10, 37244, 374).is_err());
        r["dust_threshold"] = json!(100_000_000);
        assert!(check_tier(&r, 1, 37244).is_err());
        r["dust_threshold"] = json!(37156);
        assert_eq!(fee_for(37244, 1), 38);
        assert_eq!(fee_for(37244, 10), 373);
        r["adaptive"]["used_bytes"] = json!(2058598 - 37244 - 3);
        assert!(check_tier(&r, 1, 37244).is_err());
        assert!(check_tier(&r, tier_rate("standard").unwrap(), 37244).is_ok());
        assert!(check_tier(&r, 9, 37244).is_err());
    }

    #[test]
    fn changed_or_unavailable_express_quote_requires_another_review() {
        let mut fee = qubiqoin_client::FeeInfo {
            min_relay: 1_000,
            next: 1_000,
            six: 1_000,
            day: 1_000,
            dust_threshold: None,
        };
        assert!(check_express(1_250, &fee).is_ok());
        fee.next = 1_251;
        assert!(check_express(1_250, &fee).is_err());
        fee.min_relay = 9_000;
        assert!(check_express(1_250, &fee).is_err());
    }

    #[test]
    fn express_rejects_even_one_qubit_beyond_the_exact_quote() {
        use qubiqoin_wallet_core::send::{PAY_OUTPUT_BYTES, SINGLE_OWNER_INPUT_BYTES};
        let mut wallet = test_chain::wallet_with_gap(29, 1);
        let node = test_chain::TestNode::new();
        node.mine_n(wallet.mining_address().unwrap().commitment, 9);
        wallet.sync(&node).unwrap();
        let rate = 1_250;
        let fee = fee_for(6 + SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES, rate);
        let exact = wallet.spendable_balance() - fee;
        let address = Address::new(wallet.network(), [5; 32]).encode();
        let mut build = |send, express| {
            review(
                &mut wallet,
                &[Recipient {
                    address: address.clone(),
                    amount: format_qbq(send),
                }],
                "",
                rate,
                express,
                "",
                |_| unreachable!(),
            )
        };
        let (review, _) = build(exact, true).unwrap();
        assert_eq!(review.plan.fee, fee);
        assert_eq!(review.express_rate, Some(rate));
        assert_eq!(build(exact - 1, false).unwrap().0.plan.fee, fee + 1);
        assert!(matches!(build(exact - 1, true), Err(msg) if msg.contains("Express quote")));
    }

    #[test]
    fn records_before_network_and_preserves_unknown_submissions() {
        let engine = Engine::default();
        let lease = Lease {
            engine: &engine,
            epoch: 0,
        };
        let work = tempfile::tempdir().unwrap();
        let path = work.path().join("test.wallet");
        let mut wallet = test_chain::wallet_with_gap(33, 1);
        wallet.set_unconfirmed_change_allowlist(Some(BTreeSet::new()));
        wallet.set_spend_unconfirmed_change(true);
        let node = test_chain::TestNode::new();
        node.mine_n(wallet.mining_address().unwrap().commitment, 9);
        wallet.sync(&node).unwrap();
        wallet
            .save_as(&path, "TEST-only", Argon2Params::TEST)
            .unwrap();
        let row = Recipient {
            address: "@test".into(),
            amount: "0.01".into(),
        };
        let (mut payment, summary) =
            review(&mut wallet, &[row], "", 1000, false, "", |_| Ok([4; 32])).unwrap();
        assert_eq!(
            summary["recipients"][0]["address"],
            Address::new(Network::Devnet, [4; 32]).encode()
        );
        assert!(payment.check("other").is_err());
        payment.invoice_expires = qubiqoin_core::now() - 1;
        assert!(payment.check(&payment.id).is_err());
        payment.invoice_expires = 0;
        payment.created -= TTL;
        assert!(payment.check(&payment.id).is_err());
        let plan = &mut payment.plan;
        wallet
            .sign_psqt(&mut plan.psqt, &SignOptions::default())
            .unwrap();
        let tx = wallet
            .finalize_psqt(&mut plan.psqt, &node, Some(plan.fee_ceiling))
            .unwrap();
        let load = || Wallet::open(&path, "TEST-only", None).unwrap();
        assert!(
            deliver(
                &mut wallet,
                tx.clone(),
                || lease.check(),
                |_| {
                    assert_eq!(load().pending().len(), 1);
                    Err(SourceError::Rejected("TEST".into()))
                }
            )
            .is_err()
        );
        assert!(load().pending().is_empty());
        let checks = std::cell::Cell::new(0);
        assert!(
            deliver(
                &mut wallet,
                tx.clone(),
                || {
                    let i = checks.get();
                    checks.set(i + 1);
                    check_invoice(i)
                },
                |_| panic!("expired invoice reached the network")
            )
            .is_err()
        );
        assert!(load().pending().is_empty());
        let result = deliver(
            &mut wallet,
            tx,
            || lease.check(),
            |_| Err(SourceError::Unavailable("TEST".into())),
        )
        .unwrap();
        assert_eq!(result["submission"], "unknown");
        assert_eq!(load().pending().len(), 1);
        assert_eq!(wallet.balance().available, 0);
        assert!(wallet.balance().unconfirmed > 0);
        assert_eq!(wallet.spendable_balance(), 0);

        // A later observation can prove the first transaction was relayed.
        // If it disappears between signature and broadcast, refuse its child.
        let input = wallet.unconfirmed_change()[0].coin.outpoint;
        wallet.set_unconfirmed_change_allowlist(Some(BTreeSet::from([input])));
        let recipient = Recipient {
            address: Address::new(Network::Devnet, [9; 32]).encode(),
            amount: "0.02".into(),
        };
        let (child, summary) = review(
            &mut wallet,
            &[recipient],
            "",
            1_000,
            false,
            "",
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(summary["usesPendingChange"], true);
        let calls = std::cell::Cell::new(0);
        let id = child.id.clone();
        let failure = submit(&mut wallet, child, &id, &node, lease, |wallet, _| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                wallet.set_unconfirmed_change_allowlist(Some(BTreeSet::new()));
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(calls.get(), 2);
        assert!(failure.contains("no longer available"));
        assert_eq!(wallet.spendable_balance(), 0);
        assert_eq!(load().pending().len(), 1);
    }
}
