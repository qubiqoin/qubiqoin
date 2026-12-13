//! A review is an expiring, single-use reference to an unsigned native plan.
//! No transaction bytes, signing flags or change outputs come from the UI.

use crate::{Args, Lease, Recipient, Result, wallet::Session};
use qubiqoin_client::{
    ClientOptions, Mode, NameLevel, NodeOutcome, NodeSource, NodeSourceOptions, SyncStatus,
    Verification,
    amount::{format_qbq, parse_qbq},
};
use qubiqoin_core::{
    Hash32, Network,
    address::Address,
    consensus::Utxo,
    names::is_valid_name,
    reward::Payout,
    tx::{OutPoint, Transaction},
    types::{Block, BlockHeader},
};
use qubiqoin_wallet_core::{
    ChainSource, ChainTip, FeeEstimate, NameInfo, Plan, SignOptions, SourceError, VerifiedTx,
    Wallet, WalletError,
    chain::SourceResult,
    guard::{self, Warning},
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

pub(super) struct Review {
    id: String,
    wallet_id: Hash32,
    anchor: ChainTip,
    created: Instant,
    invoice_expires: u64,
    node: String,
    plan: Plan,
    names: Vec<(String, Hash32)>,
}

impl Review {
    fn check(&self, id: &str) -> Result<()> {
        if self.id != id || self.created.elapsed() >= TTL {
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

fn review(
    wallet: &mut Wallet,
    recipients: &[Recipient],
    node: &str,
    rate: u64,
    resolve_name: impl Fn(&str) -> Result<Hash32>,
) -> Result<(Review, Value)> {
    if !(1..=32).contains(&recipients.len()) {
        return Err("Choose between 1 and 32 recipients.".into());
    }
    let mut names = Vec::new();
    let mut warnings = BTreeSet::new();
    let paid: Vec<&str> = wallet
        .state()
        .paid_addresses
        .iter()
        .map(String::as_str)
        .collect();
    let settings = wallet.settings().guard.clone();
    let mut outputs = Vec::new();
    let mut rows = Vec::new();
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
        if outputs.iter().any(|(c, _)| *c == report.commitment) {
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
    let plan = wallet.plan_payment(&outputs, rate).map_err(|e| match e {
        WalletError::InsufficientFunds { .. } => {
            "Insufficient available QBQ for these payments and their fee.".to_owned()
        }
        WalletError::FeeAboveCeiling { .. } => "The fee exceeds the wallet limit.".to_owned(),
        _ => "The wallet could not plan this payment.".to_owned(),
    })?;
    for warning in guard::check_amount(sent, plan.fee, wallet.balance().available, &settings) {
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
    let result = json!({
        "reviewId": id, "recipients": rows, "fee": format_qbq(plan.fee),
        "sent": format_qbq(sent), "debit": format_qbq(sent + plan.fee),
        "bytes": plan.size, "warnings": warnings,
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
    check_live: impl Fn() -> Result<()>,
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
    check_live()?;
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
    check_live()?;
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
        if !(1..=32).contains(&args.recipients.len()) {
            return Err("Choose between 1 and 32 recipients.".into());
        }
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
    match op {
        "sync" => Ok(json!({"lightNode": url, "verifiedTip": height})),
        "review" => {
            let clients = source.clients().map_err(|_| NODE)?;
            let fee = clients
                .first()
                .ok_or(NODE)?
                .fee()
                .map_err(|_| "Could not obtain a fee estimate.")?;
            wallet.set_node_dust_threshold(fee.dust_threshold.unwrap_or(0));
            let rate = fee.six.max(fee.min_relay).max(1_000);
            let (mut plan, mut result) = review(wallet, &args.recipients, &url, rate, |name| {
                resolve(&source, name)
            })?;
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
            for (name, target) in &plan.names {
                if resolve(&source, name)? != *target {
                    return Err("The Q-ID destination changed. Review again.".into());
                }
            }
            submit(wallet, plan, &args.review_id, &source, lease, || {
                let status = source.status().map_err(|_| NODE)?;
                if !live_tip(&source, &status)? {
                    return Err(EXPIRED.into());
                }
                Ok(())
            })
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
            |rows: &[Recipient]| review(&mut wallet, rows, "", 1000, |_| unreachable!());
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
    fn records_before_network_and_preserves_unknown_submissions() {
        let engine = Engine::default();
        let lease = Lease {
            engine: &engine,
            epoch: 0,
        };
        let work = tempfile::tempdir().unwrap();
        let path = work.path().join("test.wallet");
        let mut wallet = test_chain::wallet_with_gap(33, 1);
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
            review(&mut wallet, &[row], "", 1000, |_| Ok([4; 32])).unwrap();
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
    }
}
