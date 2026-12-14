//! Files and snapshots live inside Android's private no-backup directory.

use crate::{Args, INVALID, LOCKED, Lease, Result, addresses, payments};
use qubiqoin_client::amount::{format_qbq, format_qbq_signed};
use qubiqoin_core::{
    Network,
    address::Address,
    tx::{OutPoint, TxOut},
};
use qubiqoin_crypto::{hash::tagged, kdf::Argon2Params};
use qubiqoin_wallet_core::{
    Purpose, RecoveryPhrase, Wallet, WalletOptions, file, password,
    state::{DEFAULT_GAP_LIMIT, PendingStatus},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const FILE: &str = "mobile.wallet";
pub(super) const INVOICE_LABEL: &str = "Q-Pay invoice";
const STORAGE: &str = "Could not write the encrypted wallet. Check available device storage.";
const OPEN: &str = "Incorrect password or damaged wallet file.";
const CHECK_PROFILES: &str =
    "Could not check the other wallets. Keep your wallet files and try again.";
const DUPLICATE: &str =
    "This wallet is already on this device. Select it in Wallets instead of restoring it again.";
// A phone must leave room for the foreground UI and header verification.
// Keep three passes and use the wallet core's 64 MiB protection floor.
const MOBILE_KDF: Argon2Params = Argon2Params {
    m_cost_kib: 64 * 1024,
    t_cost: 3,
    p_cost: 4,
};

// The existing backup marker uses a network- and account-specific public
// wallet ID. Never inspect the contents of another profile's wallet file.
fn fingerprint(wallet: &Wallet) -> String {
    hex::encode(tagged("QBQ/Android/backup/v1", &wallet.wallet_id()))
}

fn present(path: &Path, directory: bool) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if (directory && meta.is_dir()) || (!directory && meta.is_file()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err(CHECK_PROFILES.into()),
    }
}

fn profile_id(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

// Mirror WalletProfiles.kt. A standalone root (including a test fixture)
// never inspects its parent. Only wallets/<32 lowercase hex> shares the
// legacy root's profile collection. Reject links and unreadable entries.
fn check_restore(root: &Path, wallet: &Wallet) -> Result<()> {
    let base = match root.parent() {
        Some(parent)
            if parent.file_name().is_some_and(|s| s == "wallets")
                && root.file_name().is_some_and(profile_id) =>
        {
            parent.parent().ok_or(CHECK_PROFILES)?
        }
        _ => root,
    };
    let id = fingerprint(wallet);
    let check = |home: &Path| -> Result<()> {
        // A surviving marker alone cannot receive funds. Allow restoring a
        // missing wallet into a different, empty profile.
        if present(&home.join(FILE), false)?
            && (present(&home.join(format!("backup-{id}")), false)?
                || present(&home.join(format!("identity-{id}")), false)?)
        {
            return Err(DUPLICATE.into());
        }
        Ok(())
    };
    if !present(base, true)? {
        return Err(CHECK_PROFILES.into());
    }
    check(base)?;
    let profiles = base.join("wallets");
    if present(&profiles, true)? {
        for entry in fs::read_dir(profiles).map_err(|_| CHECK_PROFILES)? {
            let entry = entry.map_err(|_| CHECK_PROFILES)?;
            if profile_id(&entry.file_name()) {
                if !entry.file_type().map_err(|_| CHECK_PROFILES)?.is_dir() {
                    return Err(CHECK_PROFILES.into());
                }
                check(&entry.path())?;
            }
        }
    }
    Ok(())
}

pub(super) struct Session {
    pub root: PathBuf,
    pub wallet: Wallet,
    pub review: Option<payments::Review>,
    pub pool: crate::incoming::Pool,
    pub change_checked: Option<Instant>,
}

impl Session {
    pub fn clear_change(&mut self) {
        self.wallet
            .set_unconfirmed_change_allowlist(Some(Default::default()));
        self.change_checked = None;
    }

    fn marker(&self) -> PathBuf {
        self.root
            .join(format!("backup-{}", fingerprint(&self.wallet)))
    }

    pub fn backup_confirmed(&self) -> bool {
        present(&self.marker(), false).unwrap_or(false)
    }

    fn confirm_backup(&self) -> Result<()> {
        let marker = self.marker();
        if !present(&marker, false)? {
            file::write_new(&marker, b"confirmed").map_err(|_| STORAGE)?;
        }
        Ok(())
    }

    pub fn authenticate(&self, password: &str) -> Result<()> {
        let reopened = Wallet::open(&self.root.join(FILE), password, None).map_err(|_| OPEN)?;
        if reopened.wallet_id() != self.wallet.wallet_id() {
            return Err(OPEN.into());
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<Value> {
        let wallet = &self.wallet;
        let balance = wallet.balance();
        // A display hint only. The signer repeats the live checks and never
        // relies on this timer or on a previously displayed amount.
        let fresh = self
            .change_checked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30));
        let addresses = addresses::balances(wallet, fresh);
        let confirmed_available = addresses.confirmed;
        let available = confirmed_available.saturating_add(addresses.change);
        let confirmed = self.backup_confirmed();
        let address = wallet
            .state()
            .keys
            .iter()
            .rev()
            .filter(|key| key.path.purpose == Purpose::Receive && key.issued)
            .map(|key| Address::new(wallet.network(), key.commitment).encode())
            .find(|address| {
                wallet.state().labels.get(address).map(String::as_str) != Some(INVOICE_LABEL)
            })
            .ok_or("No receiving address is available.")?;
        let incoming = self.pool.matches(wallet);
        Ok(json!({
            "exists": true, "unlocked": true, "network": wallet.network(),
            "backupConfirmed": confirmed, "address": address,
            "addresses": addresses.rows,
            "incoming": incoming.rows, "incomingTotal": format_qbq(incoming.total),
            "poolComplete": incoming.complete,
            "height": wallet.height().map(i128::from).unwrap_or(-1),
            "total": format_qbq(balance.total()), "available": format_qbq(available),
            "confirmedAvailable": format_qbq(confirmed_available),
            "pendingChange": format_qbq(balance.unconfirmed),
            "spendableChange": format_qbq(available.saturating_sub(confirmed_available)),
            "immature": format_qbq(balance.immature),
            "pending": format_qbq(balance.unconfirmed.saturating_add(balance.unconfirmed_untrusted)),
            "history": history(wallet),
        }))
    }
}

fn history(wallet: &Wallet) -> Vec<Value> {
    let pending = wallet
        .pending()
        .iter()
        .rev()
        .filter(|p| p.status == PendingStatus::Broadcast)
        .map(|p| {
            let debit =
                p.tx.outputs
                    .iter()
                    .filter(|o| !o.commitment().is_some_and(|c| wallet.is_own_key_address(c)))
                    .fold(p.fee, |sum, o| sum.saturating_add(o.value()));
            json!({
                "txid": hex::encode(p.txid), "height": -1, "time": 0, "kind": "sent",
                "amount": format_qbq_signed(-i128::from(debit)), "fee": format_qbq(p.fee),
                "status": "pending", "outputs": [],
            })
        });
    let confirmed = wallet.state().history.iter().rev().map(|entry| {
        let first = OutPoint { txid: entry.txid, index: 0 };
        let last = OutPoint { txid: entry.txid, index: u32::MAX };
        // A wallet net change alone cannot prove that an invoice was paid.
        // Export only actual confirmed PAY outputs, excluding mining rewards.
        let outputs: Vec<Value> = wallet.state().outputs.range(first..=last)
            .filter_map(|(id, owned)| match owned.output {
                TxOut::Pay { commitment, value } if !owned.reward && owned.height == entry.height => {
                    Some(json!({
                        "index": id.index, "amount": format_qbq(value),
                        "address": Address::new(wallet.network(), commitment).encode(),
                    }))
                }
                _ => None,
            }).collect();
        json!({
            "txid": hex::encode(entry.txid), "height": entry.height, "time": entry.time,
            "kind": entry.kind, "amount": format_qbq_signed(i128::from(entry.received) - i128::from(entry.spent)),
            "fee": entry.fee.map(format_qbq), "status": "confirmed", "outputs": outputs,
        })
    });
    pending.chain(confirmed).take(250).collect()
}

fn create(path: &Path, args: &Args, restore: bool, lease: Lease<'_>) -> Result<Wallet> {
    if path.try_exists().map_err(|_| STORAGE)? {
        return Err("A wallet already exists on this device. Unlock it to continue.".into());
    }
    let network = match args.network.as_str() {
        "" | "mainnet" => Network::Mainnet,
        "devnet" => Network::Devnet,
        _ => return Err("Choose mainnet or devnet.".into()),
    };
    let strength = password::strength(&args.password);
    if !strength.ok {
        return Err(strength.hint);
    }
    let phrase = if restore {
        RecoveryPhrase::parse(&args.phrase)
            .map_err(|e| format!("Check the recovery phrase. {e}"))?
    } else {
        RecoveryPhrase::generate().map_err(|_| "Secure randomness unavailable.")?
    };
    // Defer the expensive full look-ahead to the first sync. The normal
    // recovery gap is persisted before any address is returned to the app.
    let options = WalletOptions {
        gap_limit: 1,
        ..WalletOptions::default()
    };
    let mut wallet =
        Wallet::create(network, &phrase, "", options).map_err(|_| "Wallet creation failed.")?;
    if restore {
        check_restore(path.parent().ok_or(CHECK_PROFILES)?, &wallet)?;
    }
    wallet
        .new_address(None)
        .map_err(|_| "Could not create the first address.")?;
    wallet.settings_mut().gap_limit = DEFAULT_GAP_LIMIT;
    lease.check()?;
    // export_backup uses exclusive creation. An existing file is never replaced.
    wallet
        .export_backup(path, Some((&args.password, MOBILE_KDF)))
        .map_err(|_| STORAGE)?;
    Wallet::open(path, &args.password, None).map_err(|_| OPEN.into())
}

pub(super) fn run(
    active: &mut Option<Session>,
    root: &Path,
    op: &str,
    args: &Args,
    lease: Lease<'_>,
    source: Option<qubiqoin_client::NodeSource>,
) -> Result<Value> {
    let path = root.join(FILE);
    if op == "status" && active.is_none() {
        return Ok(json!({"exists": path.try_exists().map_err(|_| STORAGE)?, "unlocked": false}));
    }
    if matches!(op, "create" | "restore" | "unlock") {
        let mut wallet = if op == "unlock" {
            *active = None;
            Wallet::open(&path, &args.password, None).map_err(|_| OPEN)?
        } else {
            create(&path, args, op == "restore", lease)?
        };
        lease.check()?;
        // Identify a newly generated wallet before showing the recovery
        // words. This marker never satisfies the separate backup challenge.
        // Also cover older wallets left partway through that challenge.
        if op != "restore" {
            let id = fingerprint(&wallet);
            let identity = root.join(format!("identity-{id}"));
            if !present(&root.join(format!("backup-{id}")), false)? && !present(&identity, false)? {
                file::write_new(&identity, b"").map_err(|_| STORAGE)?;
            }
        }
        // A local pending transaction might never have reached the relay.
        // Reopening an encrypted file confers no mempool trust.
        wallet.set_unconfirmed_change_allowlist(Some(Default::default()));
        wallet.set_spend_unconfirmed_change(true);
        *active = Some(Session {
            root: root.to_owned(),
            wallet,
            review: None,
            pool: crate::incoming::Pool::default(),
            change_checked: None,
        });
    }
    let session = active.as_mut().ok_or(LOCKED)?;
    let mut extra = json!({});
    match op {
        "status" | "unlock" | "create" => {}
        "confirmBackup" | "restore" => session.confirm_backup()?,
        "reveal" | "authenticate" => session.authenticate(&args.password)?,
        "watch" => {
            extra = session.pool.info(&session.wallet);
            if extra["needsSync"] == false
                && let Some(client) = session.pool.client()
            {
                payments::refresh_change(&mut session.wallet, client);
                session.change_checked = Some(Instant::now());
            }
        }
        "newAddress" | "invoiceAddress" => {
            session.review = None;
            let invoice = op == "invoiceAddress";
            let wallet = &mut session.wallet;
            // Before the first scan, fill the key cache incrementally for
            // offline requests. The normal recovery gap still caps issuance.
            let gap = wallet.settings().gap_limit;
            if wallet.height().is_none() {
                let cached = wallet
                    .state()
                    .keys
                    .iter()
                    .filter(|key| key.path.purpose == Purpose::Receive)
                    .count();
                wallet.settings_mut().gap_limit = (cached as u32 + 1).min(gap);
            }
            let fresh = wallet.new_address(invoice.then_some(INVOICE_LABEL));
            wallet.settings_mut().gap_limit = gap;
            let address = fresh.map_err(|e| e.to_string())?;
            wallet.save().map_err(|_| STORAGE)?;
            if invoice {
                extra["invoiceAddress"] = Value::String(address.encode());
            }
        }
        "sync" | "review" | "send" | "resolve" => {
            extra = payments::run(session, op, args, lease, source.ok_or(INVALID)?)?;
        }
        _ => return Err(INVALID.into()),
    }
    lease.check()?;
    let mut response = session.snapshot()?;
    if let (Some(map), Value::Object(extra)) = (response.as_object_mut(), extra) {
        map.extend(extra);
    }
    if matches!(op, "create" | "reveal") {
        let words = session
            .wallet
            .recovery_phrase()
            .map_err(|_| LOCKED)?
            .to_text();
        response["phrase"] = Value::String(words.to_string());
    }
    Ok(response)
}
