//! What each command does.

use crate::cli::{Cli, Command, DescriptorCommand, NameCommand, PsqtCommand, Spend};
use crate::output::{Fail, R, fail, qbq};
use qubiqoin_client::amount::parse_qbq;
use qubiqoin_client::private_file::write_private;
use qubiqoin_client::{
    Answer, Mode, NameStatus, NodeOutcome, NodeSource, NodeSourceOptions, SyncStatus, Verification,
    outpoint_from_text, outpoint_to_text,
};
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::TxOut;
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::descriptor::Descriptor;
use qubiqoin_wallet_core::guard::Severity;
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::message::{LoginExpectation, LoginMessage, SignedLogin, verify_login};
use qubiqoin_wallet_core::psqt::SignerState;
use qubiqoin_wallet_core::qid::NameState;
use qubiqoin_wallet_core::scan::SyncReport;
use qubiqoin_wallet_core::send::Plan;
use qubiqoin_wallet_core::state::{Owner, PendingStatus};
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet, WalletOptions};
use qubiqoin_wallet_core::{ChainSource, Psqt};
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// The environment variable a password may come from, for automation.
pub const PASSWORD_ENV: &str = "QUBIQOIN_WALLET_PASSWORD";

struct Ctx {
    network: Network,
    wallet_path: PathBuf,
    nodes: Vec<String>,
    light: bool,
    offline: bool,
    json: bool,
    /// `--out` may replace a file that exists.
    overwrite: bool,
}

/// The relay minimum of the mempool policy every node ships with, qubit
/// per 1000 bytes: what this program knows without asking a node.
const DEFAULT_RELAY_FEE_RATE: u64 = 1_000;
/// The default of `--max-fee-rate`.
const DEFAULT_MAX_FEE_RATE: u64 = 10 * DEFAULT_RELAY_FEE_RATE;

fn default_dir(network: Network) -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("Qubiqoin"))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".qubiqoin")))
        .unwrap_or_else(|| PathBuf::from(".qubiqoin"));
    base.join(network.as_str())
}

fn default_node(network: Network) -> String {
    let port = match network {
        Network::Mainnet => 40334,
        Network::Testnet => 41334,
        Network::Devnet => 42334,
    };
    format!("http://127.0.0.1:{port}")
}

/// Reads a secret from the terminal without showing it.
fn prompt_secret(prompt: &str) -> R<Zeroizing<String>> {
    if !std::io::stdin().is_terminal() {
        return fail(format!(
            "there is no terminal to ask on; for automation set {PASSWORD_ENV} (less safe: other programs of the same user can read it)"
        ));
    }
    rpassword::prompt_password(prompt)
        .map(Zeroizing::new)
        .map_err(|e| Fail(format!("cannot read from the terminal: {}", e.kind())))
}

/// The password of an existing wallet file.
fn password() -> R<Zeroizing<String>> {
    if let Ok(p) = std::env::var(PASSWORD_ENV) {
        return Ok(Zeroizing::new(p));
    }
    prompt_secret("Wallet password: ")
}

/// A password for a new file: asked twice on a terminal.
fn new_password(what: &str) -> R<Zeroizing<String>> {
    let p = if let Ok(p) = std::env::var(PASSWORD_ENV) {
        Zeroizing::new(p)
    } else {
        let first = prompt_secret(&format!("Password for {what}: "))?;
        let second = prompt_secret("The same password again: ")?;
        if *first != *second {
            return fail("the two passwords differ; nothing was written");
        }
        first
    };
    if p.is_empty() {
        return fail("the password is empty; nothing was written");
    }
    let strength = qubiqoin_wallet_core::password::strength(&p);
    if !strength.ok {
        // The hint is a fixed text; it says nothing about the password.
        eprintln!(
            "Warning: this password is weak ({}). Whoever gets the wallet file can try passwords without limit.",
            strength.hint
        );
    }
    Ok(p)
}

/// Asks a yes/no question on the terminal. Without a terminal the answer is
/// an error: nothing is signed that nobody agreed to.
fn confirm(question: &str, yes: bool) -> R<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return fail("this needs a confirmation and there is no terminal to ask on; pass --yes");
    }
    eprint!("{question} Type yes to go on: ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| Fail(format!("cannot read from the terminal: {}", e.kind())))?;
    if line.trim() == "yes" {
        Ok(())
    } else {
        fail("not confirmed; nothing was signed or sent")
    }
}

fn level_text(v: Verification) -> String {
    match v {
        Verification::OwnNode => "validated by your own full node".into(),
        Verification::HeaderVerified => {
            "headers verified from genesis (linkage, proof of work, difficulty, time)".into()
        }
        Verification::FilterVerified => "matches the verified header's filter hash".into(),
        Verification::BlockVerified => "matches the verified header's roots".into(),
        Verification::PayoutsVerified => "matches the verified header's payout digest".into(),
        Verification::InclusionProven => {
            "proven to be created in a verified block; unspent is the node's statement".into()
        }
        Verification::Name(level) => format!("name verified to level {level:?}"),
        Verification::Claim => "the node's statement, not verifiable".into(),
    }
}

fn status_json(mode: Mode, status: &SyncStatus) -> Value {
    json!({
        "mode": match mode {
            Mode::LocalFullNode => "local full node",
            Mode::RemoteLight => "remote, verified as a light client",
        },
        "verified_height": status.tip.height,
        "verified_tip": hex::encode(status.tip.hash),
        "nodes_agreeing": status.agreeing,
        "nodes": status.nodes.iter().map(|n| json!({
            "url": n.url,
            "state": match (&n.dropped, &n.last) {
                (Some(reason), _) => format!("dropped: {reason}"),
                (None, NodeOutcome::Unavailable(why)) => format!("unavailable: {why}"),
                (None, NodeOutcome::Agrees | NodeOutcome::Adopted { .. }) => "agrees".to_string(),
                (None, NodeOutcome::Behind) => "behind".to_string(),
                (None, NodeOutcome::LighterFork) => "on a lighter fork".to_string(),
                (None, _) => "not asked".to_string(),
            },
        })).collect::<Vec<_>>(),
    })
}

impl Ctx {
    fn source(&self) -> R<NodeSource> {
        if self.offline {
            return fail("this command needs a node and --offline was given");
        }
        let one_local = self.nodes.len() == 1
            && self
                .nodes
                .iter()
                .all(|n| qubiqoin_client::NodeClient::new(n).is_ok_and(|c| c.is_loopback()));
        let mode = if one_local && !self.light {
            Mode::LocalFullNode
        } else {
            Mode::RemoteLight
        };
        let mut header_file = self.wallet_path.as_os_str().to_owned();
        header_file.push(".headers");
        Ok(NodeSource::new(
            self.network,
            &self.nodes,
            mode,
            NodeSourceOptions {
                header_file: Some(PathBuf::from(header_file)),
                ..NodeSourceOptions::default()
            },
        )?)
    }

    fn open(&self) -> R<Wallet> {
        if !self.wallet_path.is_file() {
            return fail(format!(
                "there is no wallet file at {}; make one with `new` or `restore`",
                self.wallet_path.display()
            ));
        }
        let w = Wallet::open(&self.wallet_path, &password()?, None)?;
        if w.network() != self.network {
            return fail(format!(
                "the wallet file is for {}, not for {}",
                w.network().as_str(),
                self.network.as_str()
            ));
        }
        Ok(w)
    }

    /// Opens the wallet and brings it up to the nodes' verified tip.
    fn synced(&self) -> R<(Wallet, NodeSource, SyncStatus, SyncReport)> {
        let mut w = self.open()?;
        let source = self.source()?;
        let status = source.refresh()?;
        if status.usable == 0 {
            return fail("every node was dropped: it served data that failed verification");
        }
        // A wallet that cannot reach a node says so; it does not show an
        // old state as if it were the present.
        let answered = status.nodes.iter().any(|n| {
            matches!(
                n.last,
                NodeOutcome::Agrees
                    | NodeOutcome::Adopted { .. }
                    | NodeOutcome::Behind
                    | NodeOutcome::LighterFork
            )
        });
        if !answered {
            return fail(format!(
                "no node answered ({})",
                status
                    .nodes
                    .iter()
                    .map(|n| n.url.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let report = w.sync(&source)?;
        // No output any node refuses as dust: nodes of 1.0.0 and 1.0.1
        // refuse more than later ones.
        let dust = source
            .clients()
            .unwrap_or_default()
            .iter()
            .filter_map(|c| c.fee().ok().and_then(|f| f.dust_threshold))
            .max()
            .unwrap_or(0);
        w.set_node_dust_threshold(dust);
        // The wallet's unconfirmed transactions: a node keeps its pool in
        // memory only, the answer to a submission can be lost, and a
        // reorganisation makes confirmed ones unconfirmed again. Each is
        // handed to the nodes again unless one of them has it.
        resubmit(&w, &source);
        w.save()?;
        Ok((w, source, status, report))
    }

    fn address(&self, commitment: &Hash32) -> String {
        Address::new(self.network, *commitment).encode()
    }

    /// An address, or a Q-ID name that is active: `(commitment, name)`.
    fn destination(&self, source: Option<&NodeSource>, text: &str) -> R<(Hash32, Option<String>)> {
        if let Some(name) = text.strip_suffix(".q") {
            let Some(source) = source else {
                return fail("resolving a name needs a node");
            };
            let resolved = source.resolve_name(name.as_bytes())?;
            // A payment never rests on an expiry a node merely claimed.
            if !resolved.expiry_derived {
                return fail(format!(
                    "{text} could not be verified: the expiry of its record is only what a node says"
                ));
            }
            return match (resolved.state, resolved.target) {
                (NameStatus::Active, Some(target)) => Ok((target, Some(name.to_string()))),
                (NameStatus::Grace, _) => fail(format!(
                    "{text} has expired and is in its grace period: it resolves to nothing"
                )),
                _ => fail(format!("{text} is not registered: it resolves to nothing")),
            };
        }
        match Address::decode(text) {
            Ok(a) if a.network == self.network => Ok((a.commitment, None)),
            Ok(a) => fail(format!(
                "that is a {} address and this wallet is on {}",
                a.network.as_str(),
                self.network.as_str()
            )),
            Err(e) => fail(format!("not an address: {e}")),
        }
    }
}

/// Hands every unconfirmed transaction of the wallet that no node has to
/// the nodes again, each after the transactions it spends from. Returns
/// `(txid, what happened)` for those it tried.
fn resubmit(w: &Wallet, source: &NodeSource) -> Vec<(Hash32, String)> {
    let mut out = Vec::new();
    for p in w.pending_in_order() {
        // Only when every node says it does not know the transaction.
        if !matches!(source.tx_seen(&p.txid), Ok(None)) {
            continue;
        }
        let what = match source.submit_tx(&p.tx) {
            Ok(_) => "handed to the node again".to_string(),
            Err(e) => format!("not taken: {e}"),
        };
        out.push((p.txid, what));
    }
    out
}

/// The fee rate of a spend in qubit per 1000 bytes: `--fee-rate`, or the
/// nodes' estimate, which is a claim and is therefore bounded by
/// `--max-fee-rate`.
fn fee_rate(spend: &Spend, source: &NodeSource) -> R<u64> {
    rate_from(
        spend.fee_rate.as_deref(),
        spend.max_fee_rate.as_deref(),
        source,
    )
}

/// As [`fee_rate`], from the two options as text.
fn rate_from(named: Option<&str>, ceiling: Option<&str>, source: &NodeSource) -> R<u64> {
    if let Some(text) = named {
        let rate = parse_qbq(text)?;
        if rate == 0 {
            return fail("the fee rate must be more than nothing");
        }
        return Ok(rate);
    }
    let ceiling = match ceiling {
        Some(text) => parse_qbq(text)?,
        None => DEFAULT_MAX_FEE_RATE,
    };
    let estimate = source.fee_estimate()?;
    let rate = estimate.six.max(estimate.min_relay).max(1);
    if rate > ceiling {
        return fail(format!(
            "the node's fee estimate ({} QBQ per 1000 bytes) is above the highest rate this command accepts from a node ({}): pass --fee-rate to name the rate yourself, or raise --max-fee-rate",
            qubiqoin_client::amount::format_qbq(rate),
            qubiqoin_client::amount::format_qbq(ceiling)
        ));
    }
    Ok(rate)
}

/// Applies `--max-fee` while `f` plans; the wallet's own ceiling is put
/// back afterwards.
fn with_ceiling<T>(w: &mut Wallet, spend: &Spend, f: impl FnOnce(&mut Wallet) -> R<T>) -> R<T> {
    let own = w.settings().fee_ceiling;
    if let Some(text) = &spend.max_fee {
        w.settings_mut().fee_ceiling = parse_qbq(text)?;
    }
    let result = f(w);
    w.settings_mut().fee_ceiling = own;
    result
}

fn read_psqt(path: &Path) -> R<Psqt> {
    let bytes = std::fs::read(path)
        .map_err(|e| Fail(format!("cannot read {}: {}", path.display(), e.kind())))?;
    Ok(Wallet::decode_psqt(&bytes)?)
}

/// Whether two paths name the same file, whether or not it exists.
fn same_file(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| {
        std::fs::canonicalize(p)
            .or_else(|_| std::path::absolute(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let (a, b) = (full(a), full(b));
    // A file system that ignores case names one file in two ways.
    a == b
        || (cfg!(windows)
            && a.to_string_lossy()
                .eq_ignore_ascii_case(b.to_string_lossy().as_ref()))
}

/// Writes the result of a command to the file `--out` names.
///
/// * The wallet file and its header cache are never written, whatever the
///   options: a slip of the hand must not cost a wallet.
/// * A file that exists is replaced only with `--overwrite`, or when
///   `in_place` says that replacing it is what the command is for (a PSQT
///   that is signed back into its own file).
/// * A new file is created exclusively; a replacement is atomic (the old
///   content or the new, never half of one).
fn write_text(ctx: &Ctx, path: &Path, text: &str, in_place: bool) -> R<()> {
    let mut headers = ctx.wallet_path.as_os_str().to_owned();
    headers.push(".headers");
    if same_file(path, &ctx.wallet_path) || same_file(path, Path::new(&headers)) {
        return fail(format!(
            "{} is the wallet file (or its header cache); a command never writes its output there",
            path.display()
        ));
    }
    let failed = |e: qubiqoin_wallet_core::WalletError| {
        Fail(format!("cannot write {}: {e}", path.display()))
    };
    if path.exists() {
        if !(in_place || ctx.overwrite) {
            return fail(format!(
                "{} exists already; pass --overwrite to replace it",
                path.display()
            ));
        }
        return qubiqoin_wallet_core::file::write_atomic(path, text.as_bytes()).map_err(failed);
    }
    qubiqoin_wallet_core::file::write_new(path, text.as_bytes()).map_err(failed)
}

/// Records a verified transaction in the wallet file and then hands it to
/// the nodes. Returns its id and, if no node said what it did with it, why.
///
/// * A node took it: `(txid, None)`.
/// * Every node refused it by a rule: nothing stays recorded; the refusal
///   is the error.
/// * Anything else: the outcome is not known. The transaction stays in the
///   wallet file as unconfirmed with its coins reserved, and every later
///   `sync` hands it to the nodes again: `(txid, Some(why))`.
fn send_recorded(
    w: &mut Wallet,
    source: &NodeSource,
    tx: qubiqoin_wallet_core::VerifiedTx,
) -> R<(Hash32, Option<String>)> {
    let signed = tx.tx().clone();
    let committed = w.commit(tx);
    let txid = committed.txid;
    // On disk before any node sees it: a transaction a node may hold is
    // never one the wallet has forgotten.
    if let Err(e) = w.save() {
        w.uncommit(&committed);
        return fail(format!(
            "the transaction could not be recorded in the wallet file ({e}); nothing was sent"
        ));
    }
    match source.submit_tx(&signed) {
        Ok(id) if id == txid => Ok((txid, None)),
        Ok(_) => Ok((
            txid,
            Some("the node answered with another transaction id".into()),
        )),
        Err(e @ qubiqoin_wallet_core::SourceError::Rejected(_)) => {
            w.uncommit(&committed);
            w.save()?;
            Err(qubiqoin_wallet_core::WalletError::from(e).into())
        }
        Err(qubiqoin_wallet_core::SourceError::Unavailable(why)) => Ok((txid, Some(why))),
    }
}

/// What a command reports about a transaction it handed to the nodes.
fn report_broadcast(
    map: &mut serde_json::Map<String, Value>,
    txid: &Hash32,
    unknown: Option<String>,
) {
    map.insert("txid".into(), json!(hex::encode(txid)));
    match unknown {
        None => {
            map.insert("broadcast".into(), json!("accepted"));
        }
        Some(why) => {
            map.insert("broadcast".into(), json!("unknown"));
            map.insert(
                "note".into(),
                json!(format!(
                    "No node said whether it took the transaction ({why}). It may have it. The transaction is recorded in the wallet as unconfirmed, its coins stay reserved, and every `sync` hands it to the node again. DO NOT SEND THIS PAYMENT AGAIN."
                )),
            );
        }
    }
}

fn psqt_summary(ctx: &Ctx, psqt: &Psqt) -> R<Value> {
    let s = psqt.inspect()?;
    Ok(json!({
        "txid": hex::encode(s.txid),
        "network": s.network.map(|n| n.as_str()),
        "inputs": s.inputs.iter().map(|i| json!({
            "outpoint": outpoint_to_text(&i.outpoint),
            "amount": qbq(i.value),
            "address": i.address,
            "required": i.required,
            "keys": i.keys,
            "signed": i.signers.iter().filter(|(_, st)| *st == SignerState::Complete).count(),
            "complete": i.complete,
            "after_height": i.after_height,
            "after_time": i.after_time,
            "older": i.older,
        })).collect::<Vec<_>>(),
        "outputs": s.outputs.iter().map(|o| json!({
            "index": o.index,
            "amount": qbq(o.value),
            "address": o.address,
            "name": o.name,
        })).collect::<Vec<_>>(),
        "fee": s.fee.map(qbq),
        "size": s.final_size,
        "complete": s.complete,
        "for_this_network": s.network == Some(ctx.network),
    }))
}

fn progress(done: usize, total: usize) {
    eprintln!("signed {done} of {total}");
}

/// Signs a plan, checks the result with the consensus code and hands it to
/// the node. `summary` is what the user is shown and asked about.
fn transact(
    ctx: &Ctx,
    w: &mut Wallet,
    source: &NodeSource,
    mut plan: Plan,
    yes: bool,
    mut summary: Value,
) -> R<Value> {
    if let Some(map) = summary.as_object_mut() {
        map.insert("fee".into(), qbq(plan.fee));
        map.insert("size".into(), json!(plan.size));
        map.insert("inputs".into(), json!(plan.psqt.tx.inputs.len()));
        map.insert("signatures".into(), json!(plan.own_signatures));
    }
    if !yes {
        eprint!("{}", crate::output::plain(&summary));
        eprintln!(
            "Signing takes about two seconds per signature ({} to make).",
            plan.own_signatures
        );
    }
    confirm("Sign and send this transaction?", yes)?;
    let show: &(dyn Fn(usize, usize) + Sync) = &progress;
    w.sign_psqt(
        &mut plan.psqt,
        &SignOptions {
            progress: (!ctx.json).then_some(show),
            ..SignOptions::default()
        },
    )?;
    let tx = w.finalize_psqt(&mut plan.psqt, source, Some(plan.fee_ceiling))?;
    if tx.fee() != plan.fee || tx.size() != plan.size {
        return fail("the signed transaction differs from the plan; nothing was sent");
    }
    let (txid, unknown) = send_recorded(w, source, tx)?;
    if let Some(map) = summary.as_object_mut() {
        report_broadcast(map, &txid, unknown);
    }
    Ok(summary)
}

fn cmd_new(
    ctx: &Ctx,
    phrase_out: Option<PathBuf>,
    gap_limit: u32,
    birthday: Option<u64>,
) -> R<Value> {
    if ctx.wallet_path.exists() {
        return fail(format!(
            "{} exists already; a wallet is never overwritten",
            ctx.wallet_path.display()
        ));
    }
    // Where the phrase will go is settled before anything is made: on the
    // terminal, or into a file; never both, never anywhere else.
    let to_terminal = phrase_out.is_none();
    if to_terminal && (ctx.json || !std::io::stdout().is_terminal()) {
        return fail(
            "the recovery phrase is shown only on a terminal: pass --phrase-out FILE to have it written to a file only you can read",
        );
    }
    if let Some(p) = &phrase_out
        && p.exists()
    {
        return fail(format!("{} exists already", p.display()));
    }
    let password = new_password("the new wallet")?;
    let (birthday, note) = match birthday {
        Some(b) => (b, None),
        None if ctx.offline => (
            0,
            Some("offline: the wallet will scan from the genesis block"),
        ),
        None => match ctx.source().and_then(|s| Ok(s.refresh()?)) {
            Ok(status)
                if status.nodes.iter().any(|n| {
                    matches!(n.last, NodeOutcome::Agrees | NodeOutcome::Adopted { .. })
                }) =>
            {
                (status.tip.height, None)
            }
            _ => (
                0,
                Some("no node answered: the wallet will scan from the genesis block"),
            ),
        },
    };
    let phrase = RecoveryPhrase::generate()?;
    let mut w = Wallet::create(
        ctx.network,
        &phrase,
        "",
        WalletOptions {
            account: 0,
            birthday,
            gap_limit,
        },
    )?;
    if let Some(dir) = ctx.wallet_path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)
            .map_err(|e| Fail(format!("cannot create {}: {}", dir.display(), e.kind())))?;
    }
    if let Some(path) = &phrase_out {
        // The phrase is safe on disk before the wallet exists.
        write_private(path, phrase.to_numbered_text().as_bytes())
            .map_err(|e| Fail(format!("cannot write the phrase file: {e}")))?;
    }
    if let Err(e) = w.save_as(&ctx.wallet_path, &password, Argon2Params::STRONG) {
        if let Some(path) = &phrase_out {
            let _ = std::fs::remove_file(path);
        }
        return Err(e.into());
    }
    let address = w.new_address(None)?;
    w.save()?;
    if to_terminal {
        println!("Your recovery phrase. Write down all 24 words with their numbers, in order.");
        println!("It is shown this once. Whoever has it has the money; without it and");
        println!("without the wallet file the money is gone.\n");
        print!("{}", *phrase.to_numbered_text());
        println!();
    }
    Ok(json!({
        "wallet": ctx.wallet_path.display().to_string(),
        "network": ctx.network.as_str(),
        "wallet_id": hex::encode(w.wallet_id()),
        "birthday": birthday,
        "address": address.encode(),
        "phrase_file": phrase_out.map(|p| p.display().to_string()),
        "note": note,
    }))
}

fn cmd_restore(ctx: &Ctx, phrase_file: Option<PathBuf>, gap_limit: u32, birthday: u64) -> R<Value> {
    if ctx.wallet_path.exists() {
        return fail(format!(
            "{} exists already; a wallet is never overwritten",
            ctx.wallet_path.display()
        ));
    }
    let text: Zeroizing<String> = match &phrase_file {
        Some(path) => Zeroizing::new(
            std::fs::read_to_string(path)
                .map_err(|e| Fail(format!("cannot read the phrase file: {}", e.kind())))?,
        ),
        None => prompt_secret("Recovery phrase (24 words with their numbers; not shown): ")?,
    };
    // A phrase error names a position, never a word.
    let phrase = RecoveryPhrase::parse(&text).map_err(|e| Fail(format!("recovery phrase: {e}")))?;
    drop(text);
    let password = new_password("the restored wallet")?;
    let mut w = Wallet::create(
        ctx.network,
        &phrase,
        "",
        WalletOptions {
            account: 0,
            birthday,
            gap_limit,
        },
    )?;
    if let Some(dir) = ctx.wallet_path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)
            .map_err(|e| Fail(format!("cannot create {}: {}", dir.display(), e.kind())))?;
    }
    w.save_as(&ctx.wallet_path, &password, Argon2Params::STRONG)?;
    Ok(json!({
        "wallet": ctx.wallet_path.display().to_string(),
        "network": ctx.network.as_str(),
        "wallet_id": hex::encode(w.wallet_id()),
        "birthday": birthday,
        "next": "run `sync` to find the wallet's coins",
    }))
}

fn balance_json(w: &Wallet) -> Value {
    let b = w.balance();
    json!({
        "available": qbq(b.available),
        "immature": qbq(b.immature),
        "unconfirmed": qbq(b.unconfirmed),
        "locked_in_contracts": qbq(b.locked_in_contracts),
        "names": qbq(b.names),
        "watched": qbq(b.watched),
        "total": qbq(b.total()),
    })
}

fn cmd_history(ctx: &Ctx, w: &Wallet, limit: usize) -> Value {
    let tip = w.height().unwrap_or(0);
    let mut items: Vec<Value> = Vec::new();
    for p in w.pending().iter().rev() {
        let status = match p.status {
            PendingStatus::Broadcast => "unconfirmed",
            PendingStatus::Replaced { .. } => "replaced",
            PendingStatus::Conflicted { .. } => "conflicted",
            PendingStatus::Confirmed { .. } => continue,
        };
        items.push(json!({
            "txid": hex::encode(p.txid),
            "status": status,
            "fee": qbq(p.fee),
            "confirmations": 0,
        }));
    }
    let mut history: Vec<_> = w.state().history.iter().collect();
    history.sort_by_key(|h| std::cmp::Reverse(h.height));
    for h in history {
        items.push(json!({
            "txid": hex::encode(h.txid),
            "status": "confirmed",
            "kind": format!("{:?}", h.kind).to_lowercase(),
            "height": h.height,
            "time": h.time,
            "confirmations": (tip + 1).saturating_sub(h.height),
            "received": qbq(h.received),
            "spent": qbq(h.spent),
            "fee": h.fee.map(qbq),
            "recipients": h.recipients,
        }));
    }
    items.truncate(limit);
    let _ = ctx;
    json!({ "height": tip, "transactions": items })
}

fn cmd_utxos(ctx: &Ctx, w: &Wallet) -> Value {
    let tip = w.height().unwrap_or(0);
    let spendable: Vec<_> = w.spendable_coins().iter().map(|o| o.outpoint).collect();
    let items: Vec<Value> = w
        .unspent_outputs()
        .iter()
        .map(|o| {
            json!({
                "outpoint": outpoint_to_text(&o.outpoint),
                "amount": qbq(o.output.value()),
                "address": o.output.commitment().map(|c| ctx.address(c)),
                "height": o.height,
                "confirmations": (tip + 1).saturating_sub(o.height),
                "kind": match &o.output {
                    TxOut::Pay { .. } if o.reward => "reward",
                    TxOut::Pay { .. } => "pay",
                    TxOut::Data { .. } => "data",
                    TxOut::NameCommit { .. } => "name_commit",
                    TxOut::Name { .. } => "name",
                },
                "owner": match o.owner {
                    Owner::Key(_) => "key",
                    Owner::Contract { .. } => "contract",
                    Owner::Watch => "watched",
                },
                "spendable": spendable.contains(&o.outpoint),
            })
        })
        .collect();
    json!({ "height": tip, "outputs": items })
}

/// Pays every `(destination, amount)` in one transaction.
fn cmd_pay(
    ctx: &Ctx,
    payments: &[(String, u64)],
    spend: &Spend,
    allow_dangerous: bool,
) -> R<Value> {
    if payments.iter().any(|(_, amount)| *amount == 0) {
        return fail("the amount must be more than nothing");
    }
    let (mut w, source, _, _) = ctx.synced()?;
    let mut outputs: Vec<(Hash32, u64)> = Vec::with_capacity(payments.len());
    let mut names: Vec<Option<String>> = Vec::with_capacity(payments.len());
    for (to, amount) in payments {
        let (commitment, name) = ctx.destination(Some(&source), to)?;
        outputs.push((commitment, *amount));
        names.push(name);
    }
    let rate = fee_rate(spend, &source)?;
    let plan = with_ceiling(&mut w, spend, |w| Ok(w.plan_payment(&outputs, rate)?))?;
    // Transaction Guard: what a person should see before paying.
    let mut shown: Vec<Value> = Vec::with_capacity(payments.len());
    for (((to, amount), (commitment, _)), name) in payments.iter().zip(&outputs).zip(&names) {
        let check = w.check_payment(to, *amount, plan.fee, &source)?;
        if check.commitment != *commitment {
            return fail("a destination resolved to two different addresses; nothing was sent");
        }
        let dangerous: Vec<String> = check
            .warnings
            .iter()
            .filter(|x| x.severity() == Severity::Danger)
            .map(|x| format!("{x:?}"))
            .collect();
        if !dangerous.is_empty() && !allow_dangerous {
            return fail(format!(
                "the Transaction Guard calls the payment to {} dangerous ({}); nothing was sent. Look again; if you are sure, pass --allow-dangerous",
                check.address,
                dangerous.join(", ")
            ));
        }
        shown.push(json!({
            "to": check.address,
            "name": name.as_ref().map(|n| format!("{n}.q")),
            "amount": qbq(*amount),
            "warnings": check.warnings.iter()
                .map(|x| format!("{:?}: {x:?}", x.severity()))
                .collect::<Vec<_>>(),
        }));
    }
    // One payment is shown flat; several as a list.
    let summary = match shown.as_slice() {
        [one] => one.clone(),
        _ => json!({ "payments": shown }),
    };
    let out = transact(ctx, &mut w, &source, plan, spend.yes, summary)?;
    let paid: Vec<&String> = names.iter().flatten().collect();
    if !paid.is_empty() {
        for n in paid {
            w.note_paid_name(n);
        }
        w.save()?;
    }
    Ok(out)
}

fn cmd_send(ctx: &Ctx, to: &str, amount: &str, spend: &Spend, allow_dangerous: bool) -> R<Value> {
    cmd_pay(
        ctx,
        &[(to.to_string(), parse_qbq(amount)?)],
        spend,
        allow_dangerous,
    )
}

fn cmd_send_many(ctx: &Ctx, payments: &[String], spend: &Spend, allow_dangerous: bool) -> R<Value> {
    let mut parsed = Vec::with_capacity(payments.len());
    for p in payments {
        let Some((to, amount)) = p.rsplit_once('=') else {
            return fail("a payment is written address=amount");
        };
        parsed.push((to.to_string(), parse_qbq(amount)?));
    }
    cmd_pay(ctx, &parsed, spend, allow_dangerous)
}

fn cmd_bump(ctx: &Ctx, txid: &str, spend: &Spend) -> R<Value> {
    let Ok(id) = hex::decode(txid)
        .map_err(|_| ())
        .and_then(|v| Hash32::try_from(v).map_err(|_| ()))
    else {
        return fail("a transaction id is 64 hexadecimal characters");
    };
    let (mut w, source, _, _) = ctx.synced()?;
    let Some(old_fee) = w
        .pending()
        .iter()
        .find(|p| p.txid == id && p.status == PendingStatus::Broadcast)
        .map(|p| p.fee)
    else {
        return fail("no unconfirmed transaction of this wallet has that id");
    };
    let Some(text) = spend.fee_rate.as_deref() else {
        return fail("give the new fee rate with --fee-rate");
    };
    let rate = rate_from(Some(text), None, &source)?;
    let plan = with_ceiling(&mut w, spend, |w| Ok(w.plan_fee_bump(&id, rate)?))?;
    let summary = json!({
        "replaces": txid,
        "old_fee": qbq(old_fee),
    });
    transact(ctx, &mut w, &source, plan, spend.yes, summary)
}

fn cmd_descriptor(ctx: &Ctx, command: DescriptorCommand) -> R<Value> {
    match command {
        DescriptorCommand::Key => {
            let mut w = ctx.open()?;
            let key = w.new_contract_key()?;
            w.save()?;
            Ok(json!({
                "key_id": hex::encode(key.key_id),
                "key_bundle": hex::encode(&key.bundle),
                "note": "give the key id to the other participants; the bundle lets them check it",
            }))
        }
        DescriptorCommand::Multi { k, keys } => {
            let mut ids: Vec<Hash32> = Vec::with_capacity(keys.len());
            for text in &keys {
                let Ok(id) = hex::decode(text)
                    .map_err(|_| ())
                    .and_then(|v| Hash32::try_from(v).map_err(|_| ()))
                else {
                    return fail("a key id is 64 hexadecimal characters");
                };
                ids.push(id);
            }
            ids.sort();
            let d = Descriptor::Multi { k, keys: ids };
            let policy = d.policy()?;
            Ok(json!({
                "descriptor": d.encode(ctx.network),
                "address": ctx.address(&policy.commitment()),
                "note": "every participant imports this descriptor and keeps a copy outside the wallet: the recovery phrase alone does not bring a contract back",
            }))
        }
        DescriptorCommand::Import {
            descriptor,
            label,
            scan_from,
            backed_up,
        } => {
            let mut w = ctx.open()?;
            let commitment = w.import_descriptor(&descriptor, &label, scan_from)?;
            if backed_up {
                w.confirm_descriptor_backup(&commitment)?;
            }
            w.save()?;
            let record = w
                .contracts()
                .iter()
                .find(|c| c.commitment == commitment)
                .cloned();
            Ok(json!({
                "address": ctx.address(&commitment),
                "own_keys": record.as_ref().map_or(0, |r| r.own_keys.len()),
                "backup_confirmed": record.is_some_and(|r| r.backup_confirmed),
            }))
        }
        DescriptorCommand::Export { address } => {
            let w = ctx.open()?;
            let (commitment, _) = ctx.destination(None, &address)?;
            Ok(json!({ "descriptor": w.export_descriptor(&commitment)? }))
        }
        DescriptorCommand::List => {
            let w = ctx.open()?;
            let items: Vec<Value> = w
                .contracts()
                .iter()
                .map(|c| {
                    let balance: u64 = w
                        .contract_outputs(&c.commitment)
                        .iter()
                        .map(|o| o.output.value())
                        .sum();
                    json!({
                        "address": ctx.address(&c.commitment),
                        "label": c.label,
                        "descriptor": c.descriptor,
                        "own_keys": c.own_keys.len(),
                        "backup_confirmed": c.backup_confirmed,
                        "balance": qbq(balance),
                        "outputs": w.contract_outputs(&c.commitment).iter()
                            .map(|o| outpoint_to_text(&o.outpoint)).collect::<Vec<_>>(),
                    })
                })
                .collect();
            Ok(json!({ "contracts": items }))
        }
    }
}

fn emit_psqt(ctx: &Ctx, psqt: &Psqt, out: Option<&Path>, extra: Value) -> R<Value> {
    emit_psqt_to(ctx, psqt, out, extra, false)
}

/// As [`emit_psqt`]; `in_place` when the output file is the command's own
/// input, which it is meant to replace.
fn emit_psqt_to(
    ctx: &Ctx,
    psqt: &Psqt,
    out: Option<&Path>,
    extra: Value,
    in_place: bool,
) -> R<Value> {
    let text = psqt.to_base64();
    let mut result = psqt_summary(ctx, psqt)?;
    if let (Some(map), Some(more)) = (result.as_object_mut(), extra.as_object()) {
        for (k, v) in more {
            map.insert(k.clone(), v.clone());
        }
    }
    match out {
        Some(path) => {
            write_text(ctx, path, &text, in_place)?;
            if let Some(map) = result.as_object_mut() {
                map.insert("file".into(), json!(path.display().to_string()));
            }
        }
        None => {
            if let Some(map) = result.as_object_mut() {
                map.insert("psqt".into(), json!(text));
            }
        }
    }
    Ok(result)
}

fn cmd_psqt(ctx: &Ctx, command: PsqtCommand) -> R<Value> {
    match command {
        PsqtCommand::Create {
            to,
            amount,
            spend,
            branch,
            fee_rate: rate_text,
            out,
        } => {
            let (mut w, source, _, _) = ctx.synced()?;
            let (commitment, _) = ctx.destination(Some(&source), &to)?;
            let rate = rate_from(rate_text.as_deref(), None, &source)?;
            let plan = match (spend, amount) {
                (Some(outpoint), None) => {
                    let outpoint = outpoint_from_text(&outpoint)?;
                    w.plan_contract_spend(&outpoint, branch, commitment, rate)?
                }
                (None, Some(amount)) => {
                    w.plan_payment(&[(commitment, parse_qbq(&amount)?)], rate)?
                }
                _ => {
                    return fail(
                        "give --amount (a payment from the wallet) or --spend txid:index (a contract output), not both",
                    );
                }
            };
            // The coins stay reserved until the transaction is sent or one
            // of its inputs is spent.
            w.store_psqt(&plan.psqt, "made by psqt create");
            w.save()?;
            emit_psqt(ctx, &plan.psqt, out.as_deref(), json!({}))
        }
        PsqtCommand::Inspect { file } => {
            let psqt = read_psqt(&file)?;
            let mut result = psqt_summary(ctx, &psqt)?;
            // What it means for this wallet, if there is one to ask.
            if ctx.wallet_path.is_file() {
                let w = ctx.open()?;
                let review = w.review_psqt(&psqt)?;
                if let Some(map) = result.as_object_mut() {
                    map.insert(
                        "this_wallet".into(),
                        json!({
                            "own_inputs": review.own_inputs,
                            "would_sign_inputs": review.signable_inputs,
                            "mismatched_inputs": review.mismatched_inputs,
                            "own_outputs": review.own_outputs,
                            "spent_from_wallet": qbq(review.spent_from_wallet),
                            "paid_to_wallet": qbq(review.paid_to_wallet),
                            "net_cost": qbq(review.net_cost()),
                        }),
                    );
                }
            }
            Ok(result)
        }
        PsqtCommand::Sign { file, out, yes } => {
            let mut psqt = read_psqt(&file)?;
            // An online wallet compares the outputs it does not know with
            // the chain; an offline one signs what is shown.
            let (w, source) = if ctx.offline {
                (ctx.open()?, None)
            } else {
                let (w, source, _, _) = ctx.synced()?;
                (w, Some(source))
            };
            let review = w.review_psqt(&psqt)?;
            if !review.mismatched_inputs.is_empty() {
                return fail(format!(
                    "inputs {:?} show another output than this wallet has recorded; nothing was signed",
                    review.mismatched_inputs
                ));
            }
            if review.signable_inputs.is_empty() {
                return fail("this wallet holds no key that this PSQT still needs");
            }
            let summary = psqt_summary(ctx, &psqt)?;
            if !yes {
                eprint!("{}", crate::output::plain(&summary));
                eprintln!(
                    "This wallet would sign inputs {:?}; it spends {} QBQ of its own coins and gets {} QBQ back.",
                    review.signable_inputs,
                    qubiqoin_client::amount::format_qbq(review.spent_from_wallet),
                    qubiqoin_client::amount::format_qbq(review.paid_to_wallet)
                );
            }
            confirm("Sign this transaction?", yes)?;
            let show: &(dyn Fn(usize, usize) + Sync) = &progress;
            let chain: Option<&dyn ChainSource> = source.as_ref().map(|s| s as &dyn ChainSource);
            let report = w.sign_psqt(
                &mut psqt,
                &SignOptions {
                    progress: (!ctx.json).then_some(show),
                    source: chain,
                    ..SignOptions::default()
                },
            )?;
            // Without --out the signed PSQT goes back into its own file
            // (replaced atomically); with --out, into a new one.
            let in_place = out.is_none();
            let target = out.unwrap_or(file);
            emit_psqt_to(
                ctx,
                &psqt,
                Some(&target),
                json!({
                    "signatures_added": report.signed,
                    "inputs_not_checked_against_the_chain": report.unverified_inputs,
                    "invalid_signatures_replaced": report.invalid_replaced.len(),
                }),
                in_place,
            )
        }
        PsqtCommand::Combine { files, out } => {
            let Some((first, rest)) = files.split_first() else {
                return fail("give the PSQT files to combine");
            };
            let mut psqt = read_psqt(first)?;
            for path in rest {
                psqt.combine(&read_psqt(path)?)?;
            }
            emit_psqt(ctx, &psqt, Some(&out), json!({}))
        }
        PsqtCommand::Finalize { file, out } => {
            let mut psqt = read_psqt(&file)?;
            let (w, source, _, _) = ctx.synced()?;
            let tx = w.finalize_psqt(&mut psqt, &source, None)?;
            let text = hex::encode(tx.tx().to_bytes());
            let mut result = json!({
                "txid": hex::encode(tx.txid()),
                "fee": qbq(tx.fee()),
                "size": tx.size(),
                "valid": true,
            });
            match (&out, result.as_object_mut()) {
                (Some(path), Some(map)) => {
                    write_text(ctx, path, &text, false)?;
                    map.insert("file".into(), json!(path.display().to_string()));
                }
                (None, Some(map)) => {
                    map.insert("hex".into(), json!(text));
                }
                _ => {}
            }
            Ok(result)
        }
        PsqtCommand::Broadcast { file } => {
            let mut psqt = read_psqt(&file)?;
            let (mut w, source, _, _) = ctx.synced()?;
            let tx = w.finalize_psqt(&mut psqt, &source, None)?;
            let (fee, size) = (tx.fee(), tx.size());
            let (txid, unknown) = send_recorded(&mut w, &source, tx)?;
            let mut result = json!({
                "fee": qbq(fee),
                "size": size,
            });
            if let Some(map) = result.as_object_mut() {
                report_broadcast(map, &txid, unknown);
            }
            Ok(result)
        }
    }
}

fn clean_name(text: &str) -> R<String> {
    let name = text.strip_suffix(".q").unwrap_or(text);
    if !qubiqoin_core::names::is_valid_name(name.as_bytes()) {
        return fail("a name is 3 to 32 characters of a-z, 0-9 and single hyphens inside");
    }
    Ok(name.to_string())
}

fn cmd_name(ctx: &Ctx, command: NameCommand) -> R<Value> {
    match command {
        NameCommand::Commit {
            name,
            target,
            spend,
        } => {
            let name = clean_name(&name)?;
            let (mut w, source, _, _) = ctx.synced()?;
            // The pre-commitment binds the address the name will resolve to.
            let target = match target {
                Some(t) => Some(ctx.destination(Some(&source), &t)?.0),
                None => None,
            };
            let rate = fee_rate(&spend, &source)?;
            let plan = with_ceiling(&mut w, &spend, |w| {
                Ok(w.plan_name_commit_for(&name, target, rate)?)
            })?;
            // The salt of the pre-commitment must be on disk before the
            // transaction is.
            w.save()?;
            let min = ctx.network.params().qid_commit_min;
            let summary = json!({
                "name": format!("{name}.q"),
                "step": "pre-commitment",
                "next": format!("when this transaction has {min} confirmations: name register {name}"),
            });
            transact(ctx, &mut w, &source, plan, spend.yes, summary)
        }
        NameCommand::Register {
            name,
            target,
            spend,
        } => {
            let name = clean_name(&name)?;
            let (mut w, source, _, _) = ctx.synced()?;
            let target = match target {
                Some(t) => Some(ctx.destination(Some(&source), &t)?.0),
                None => None,
            };
            let rate = fee_rate(&spend, &source)?;
            let plan = with_ceiling(&mut w, &spend, |w| {
                Ok(w.plan_name_register(&name, target, rate, &source)?)
            })?;
            let summary = json!({
                "name": format!("{name}.q"),
                "step": "registration",
                "name_fee": qbq(plan.name_fee),
            });
            transact(ctx, &mut w, &source, plan, spend.yes, summary)
        }
        NameCommand::Update {
            name,
            target,
            spend,
        } => {
            let name = clean_name(&name)?;
            let (mut w, source, _, _) = ctx.synced()?;
            let (commitment, _) = ctx.destination(Some(&source), &target)?;
            let rate = fee_rate(&spend, &source)?;
            let plan = with_ceiling(&mut w, &spend, |w| {
                Ok(w.plan_name_update(&name, commitment, rate)?)
            })?;
            let summary = json!({
                "name": format!("{name}.q"),
                "step": "update",
                "target": ctx.address(&commitment),
            });
            transact(ctx, &mut w, &source, plan, spend.yes, summary)
        }
        NameCommand::Transfer {
            name,
            address,
            spend,
        } => {
            let name = clean_name(&name)?;
            let (mut w, source, _, _) = ctx.synced()?;
            let (commitment, _) = ctx.destination(Some(&source), &address)?;
            let rate = fee_rate(&spend, &source)?;
            let plan = with_ceiling(&mut w, &spend, |w| {
                Ok(w.plan_name_transfer(&name, commitment, None, rate)?)
            })?;
            let summary = json!({
                "name": format!("{name}.q"),
                "step": "transfer",
                "new_owner": ctx.address(&commitment),
            });
            transact(ctx, &mut w, &source, plan, spend.yes, summary)
        }
        NameCommand::Renew { name, spend } => {
            let name = clean_name(&name)?;
            let (mut w, source, _, _) = ctx.synced()?;
            let rate = fee_rate(&spend, &source)?;
            let plan = with_ceiling(&mut w, &spend, |w| Ok(w.plan_name_renew(&name, rate)?))?;
            let summary = json!({
                "name": format!("{name}.q"),
                "step": "renewal",
                "name_fee": qbq(plan.name_fee),
            });
            transact(ctx, &mut w, &source, plan, spend.yes, summary)
        }
        NameCommand::List => {
            let (w, _, _, _) = ctx.synced()?;
            let names: Vec<Value> = w
                .names()
                .iter()
                .map(|n| {
                    json!({
                        "name": format!("{}.q", n.name),
                        "owner": ctx.address(&n.owner),
                        "target": ctx.address(&n.target),
                        "registered": n.registered,
                        "expiry": n.expiry,
                        "state": match n.state {
                            NameState::Active => "active",
                            NameState::Grace => "grace",
                            NameState::Expired => "expired",
                            NameState::Unknown => "unknown",
                        },
                    })
                })
                .collect();
            let commits: Vec<Value> = w
                .open_commits()
                .iter()
                .map(|c| {
                    json!({
                        "name": format!("{}.q", c.name),
                        "confirmed_height": c.confirmed_height,
                        "register_from": c.register_from,
                        "register_until": c.register_until,
                    })
                })
                .collect();
            Ok(json!({
                "height": w.height(),
                "names": names,
                "open_commitments": commits,
            }))
        }
        NameCommand::Resolve { name } => {
            let name = clean_name(&name)?;
            let source = ctx.source()?;
            source.refresh()?;
            let r = source.resolve_name(name.as_bytes())?;
            Ok(json!({
                "name": format!("{name}.q"),
                "state": match r.state {
                    NameStatus::Active => "active",
                    NameStatus::Grace => "grace",
                    NameStatus::Available => "available",
                    NameStatus::OpeningSoon => "opening_soon",
                },
                "address": r.target.map(|t| ctx.address(&t)),
                "owner": r.owner.map(|o| ctx.address(&o)),
                "registered": r.record.map(|x| x.registered),
                "expiry": r.record.map(|x| x.expiry),
                "as_of_height": r.as_of,
                "verification": level_text(r.level),
            }))
        }
        NameCommand::Offer { name, price, out } => {
            let name = clean_name(&name)?;
            let price = parse_qbq(&price)?;
            let (mut w, _, _, _) = ctx.synced()?;
            let show: &(dyn Fn(usize, usize) + Sync) = &progress;
            let psqt = w.offer_name_sale(
                &name,
                price,
                &SignOptions {
                    progress: (!ctx.json).then_some(show),
                    ..SignOptions::default()
                },
            )?;
            w.save()?;
            emit_psqt(
                ctx,
                &psqt,
                out.as_deref(),
                json!({
                    "offer": format!("{name}.q"),
                    "price": qbq(price),
                    "note": "whoever completes this transaction gets the name and pays you the price; to withdraw the offer, update or renew the name",
                }),
            )
        }
        NameCommand::Accept {
            file,
            max_price,
            target,
            spend,
        } => {
            let offer = read_psqt(&file)?;
            let max_price = parse_qbq(&max_price)?;
            let (mut w, source, _, _) = ctx.synced()?;
            let target = match target {
                Some(t) => Some(ctx.destination(Some(&source), &t)?.0),
                None => None,
            };
            let rate = fee_rate(&spend, &source)?;
            let plan = with_ceiling(&mut w, &spend, |w| {
                Ok(w.accept_name_sale(&offer, max_price, target, rate, &source)?)
            })?;
            let summary = json!({
                "step": "purchase of a name",
                "price": plan.psqt.tx.outputs.first().map(|o| qbq(o.value())),
            });
            transact(ctx, &mut w, &source, plan, spend.yes, summary)
        }
    }
}

fn cmd_sign_message(
    ctx: &Ctx,
    domain: String,
    nonce: String,
    statement: String,
    address: Option<String>,
    ttl: u64,
    out: Option<PathBuf>,
) -> R<Value> {
    let mut w = ctx.open()?;
    let commitment = match address {
        Some(a) => ctx.destination(None, &a)?.0,
        None => {
            let a = w.identity_address()?;
            w.save()?;
            a.commitment
        }
    };
    let now = qubiqoin_core::now();
    let message = LoginMessage {
        domain,
        network: ctx.network,
        address: commitment,
        nonce,
        issued_at: now,
        expires_at: now.saturating_add(ttl.max(1)),
        statement,
    };
    message.validate()?;
    // The user sees what is signed: above all, the domain.
    eprintln!("{}\n", message.display_text());
    let signed = w.sign_login(&message)?;
    let mut result = json!({
        "address": ctx.address(&commitment),
        "domain": message.domain,
        "expires_at": message.expires_at,
    });
    match (&out, result.as_object_mut()) {
        (Some(path), Some(map)) => {
            write_text(ctx, path, &signed.to_base64(), false)?;
            map.insert("file".into(), json!(path.display().to_string()));
        }
        (None, Some(map)) => {
            map.insert("signed_message".into(), json!(signed.to_base64()));
        }
        _ => {}
    }
    Ok(result)
}

fn cmd_verify_message(ctx: &Ctx, message: &str, domain: &str, nonce: &str) -> R<Value> {
    let text = match message.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|e| Fail(format!("cannot read {path}: {}", e.kind())))?,
        None => message.to_string(),
    };
    let signed = SignedLogin::from_base64(&text)?;
    let address = verify_login(
        &signed,
        &LoginExpectation {
            domain,
            network: ctx.network,
            nonce,
            now: qubiqoin_core::now(),
        },
    )?;
    Ok(json!({
        "valid": true,
        "address": ctx.address(&address),
        "statement": signed.message.statement,
        "expires_at": signed.message.expires_at,
    }))
}

fn cmd_info(ctx: &Ctx) -> R<Value> {
    let w = ctx.open()?;
    let node = if ctx.offline {
        json!("offline")
    } else {
        let source = ctx.source()?;
        let status = source.refresh()?;
        let mut v = status_json(source.mode(), &status);
        if let Some(map) = v.as_object_mut() {
            map.insert(
                "how_far_answers_are_verified".into(),
                json!({
                    "headers": level_text(source.verification_of(Answer::Header)),
                    "filters": level_text(source.verification_of(Answer::Filter)),
                    "blocks": level_text(source.verification_of(Answer::Block)),
                    "payouts": level_text(source.verification_of(Answer::Payouts)),
                    "unspent_outputs": level_text(source.verification_of(Answer::Utxo)),
                    "names": level_text(source.verification_of(Answer::NameRecord)),
                    "fee_estimates": level_text(source.verification_of(Answer::FeeEstimate)),
                }),
            );
        }
        v
    };
    let state = w.state();
    Ok(json!({
        "wallet": ctx.wallet_path.display().to_string(),
        "network": ctx.network.as_str(),
        "wallet_id": hex::encode(w.wallet_id()),
        "watch_only": w.is_watch_only(),
        "scanned_height": w.height(),
        "birthday": state.birthday,
        "addresses_handed_out": state.keys.iter().filter(|k| k.issued).count(),
        "contracts": state.contracts.len(),
        "unconfirmed_transactions": w.pending().iter()
            .filter(|p| p.status == PendingStatus::Broadcast).count(),
        "warnings": w.warnings().iter().map(|x| format!("{x:?}")).collect::<Vec<_>>(),
        "balance": balance_json(&w),
        "node": node,
    }))
}

/// Runs the command line. Returns what to print.
pub fn run(args: Cli) -> R<Value> {
    let Some(network) = Network::parse(&args.network) else {
        return fail("unknown network: use mainnet, testnet or devnet");
    };
    if !network.params().is_launched() {
        return fail(format!(
            "{} has not been launched: its genesis block is not frozen. Use --network testnet or devnet",
            network.as_str()
        ));
    }
    let ctx = Ctx {
        network,
        wallet_path: args
            .wallet
            .unwrap_or_else(|| default_dir(network).join("wallet.qbq")),
        nodes: if args.nodes.is_empty() {
            vec![default_node(network)]
        } else {
            args.nodes
        },
        light: args.light,
        offline: args.offline,
        json: args.json,
        overwrite: args.overwrite,
    };
    match args.command {
        Command::New {
            phrase_out,
            gap_limit,
            birthday,
        } => cmd_new(&ctx, phrase_out, gap_limit, birthday),
        Command::Restore {
            phrase_file,
            gap_limit,
            birthday,
        } => cmd_restore(&ctx, phrase_file, gap_limit, birthday),
        Command::Address { label } => {
            let mut w = ctx.open()?;
            let address = w.new_address(label.as_deref())?;
            w.save()?;
            Ok(json!({ "address": address.encode() }))
        }
        Command::MiningAddress { rotate } => {
            let mut w = ctx.open()?;
            let address = if rotate {
                w.rotate_mining_address()?
            } else {
                w.mining_address()?
            };
            w.save()?;
            Ok(json!({ "address": address.encode() }))
        }
        Command::Balance => {
            let (w, _, _, _) = ctx.synced()?;
            Ok(json!({ "height": w.height(), "balance": balance_json(&w) }))
        }
        Command::Sync => {
            let (w, source, status, report) = ctx.synced()?;
            let mut v = status_json(source.mode(), &status);
            if let Some(map) = v.as_object_mut() {
                map.insert("scanned_height".into(), json!(w.height()));
                map.insert("scanned_from".into(), json!(report.scanned_from));
                map.insert("blocks_fetched".into(), json!(report.blocks_fetched));
                map.insert("outputs_found".into(), json!(report.outputs_found));
                map.insert("outputs_spent".into(), json!(report.outputs_spent));
                map.insert("rewound_to".into(), json!(report.rewound_to));
                map.insert("balance".into(), balance_json(&w));
            }
            Ok(v)
        }
        Command::History { limit } => {
            let (w, _, _, _) = ctx.synced()?;
            Ok(cmd_history(&ctx, &w, limit))
        }
        Command::Send {
            to,
            amount,
            spend,
            allow_dangerous,
        } => cmd_send(&ctx, &to, &amount, &spend, allow_dangerous),
        Command::SendMany {
            payments,
            spend,
            allow_dangerous,
        } => cmd_send_many(&ctx, &payments, &spend, allow_dangerous),
        Command::BumpFee { txid, spend } => cmd_bump(&ctx, &txid, &spend),
        Command::Utxos => {
            let (w, _, _, _) = ctx.synced()?;
            Ok(cmd_utxos(&ctx, &w))
        }
        Command::Backup {
            destination,
            new_password: own,
        } => {
            let w = ctx.open()?;
            if own {
                let p = new_password("the backup")?;
                w.export_backup(&destination, Some((&p, Argon2Params::STRONG)))?;
            } else {
                w.export_backup(&destination, None)?;
            }
            Ok(json!({
                "backup": destination.display().to_string(),
                "opens_with": if own { "its own password" } else { "the wallet's password" },
            }))
        }
        Command::Descriptor { command } => cmd_descriptor(&ctx, command),
        Command::Psqt { command } => cmd_psqt(&ctx, command),
        Command::Name { command } => cmd_name(&ctx, command),
        Command::SignMessage {
            domain,
            nonce,
            statement,
            address,
            ttl,
            out,
        } => cmd_sign_message(&ctx, domain, nonce, statement, address, ttl, out),
        Command::VerifyMessage {
            message,
            domain,
            nonce,
        } => cmd_verify_message(&ctx, &message, &domain, &nonce),
        Command::Info => cmd_info(&ctx),
    }
}
