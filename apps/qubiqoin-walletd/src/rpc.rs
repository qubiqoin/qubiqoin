//! The JSON-RPC methods of `docs/spec/api.md` section 4: dispatch, and the
//! methods that read the wallet. Sending, names and partially signed
//! transactions are in [`crate::send`].
//!
//! Parameter order, result field names and error codes follow Bitcoin Core
//! where the meaning is the same. Parameters are positional.

use crate::auth::Auth;
use crate::config::Config;
use crate::engine::{Core, Handle, mode_name};
use crate::error::{
    RPC_INVALID_ADDRESS_OR_KEY, RPC_INVALID_PARAMETER, RPC_METHOD_DEPRECATED, RPC_METHOD_NOT_FOUND,
    RPC_MISC_ERROR, RPC_WALLET_ERROR, RpcError, Rr,
};
use crate::json::{Jv, Param};
use crate::ledger::{Entry, Kind, drafts, spends_own_coin};
use crate::obj;
use crate::signer::Signer;
use qubiqoin_client::NameStatus;
use qubiqoin_core::Hash32;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_wallet_core::keys::Purpose;
use qubiqoin_wallet_core::state::{Owner, PendingStatus};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// What every request handler shares.
pub struct Shared {
    pub cfg: Arc<Config>,
    pub engine: Handle<Core>,
    pub signer: Handle<Signer>,
    /// Unix time until which the wallet is unlocked; 0 while locked.
    pub unlocked_until: Arc<AtomicU64>,
    pub auth: Auth,
    /// `true` is sent when the daemon should stop.
    pub stop: tokio::sync::watch::Sender<bool>,
    pub started: Instant,
    /// The request ids of the sends that are being worked on.
    pub in_flight: std::sync::Mutex<HashSet<String>>,
}

impl Shared {
    pub fn is_unlocked(&self) -> bool {
        self.unlocked_until.load(Ordering::SeqCst) > qubiqoin_core::now()
    }
    pub fn require_unlocked(&self) -> Rr<()> {
        if self.is_unlocked() {
            Ok(())
        } else {
            Err(RpcError::locked())
        }
    }
}

/// The positional parameters of one request.
pub struct Args<'a>(pub &'a [Param]);

impl<'a> Args<'a> {
    /// The parameter at `i`, unless it is missing or `null`.
    pub fn get(&self, i: usize) -> Option<&'a Param> {
        self.0.get(i).filter(|p| !p.is_null())
    }
    pub fn max(&self, n: usize, method: &str) -> Rr<()> {
        if self.0.len() > n {
            return Err(RpcError::new(
                RPC_INVALID_PARAMETER,
                format!("{method} takes at most {n} parameters"),
            ));
        }
        Ok(())
    }
    pub fn opt_str(&self, i: usize, name: &str) -> Rr<Option<String>> {
        match self.get(i) {
            None => Ok(None),
            Some(p) => p
                .str()
                .map(Some)
                .ok_or_else(|| RpcError::type_error(format!("{name} must be a string"))),
        }
    }
    pub fn str(&self, i: usize, name: &str) -> Rr<String> {
        self.opt_str(i, name)?
            .ok_or_else(|| RpcError::type_error(format!("{name} is required and must be a string")))
    }
    pub fn opt_u64(&self, i: usize, name: &str) -> Rr<Option<u64>> {
        match self.get(i) {
            None => Ok(None),
            Some(p) => p.u64().map(Some).ok_or_else(|| {
                RpcError::type_error(format!("{name} must be a non-negative whole number"))
            }),
        }
    }
    pub fn opt_bool(&self, i: usize, name: &str) -> Rr<Option<bool>> {
        match self.get(i) {
            None => Ok(None),
            Some(p) => p
                .bool()
                .map(Some)
                .ok_or_else(|| RpcError::type_error(format!("{name} must be true or false"))),
        }
    }
    /// An amount in QBQ: qubit.
    pub fn amount(&self, i: usize, name: &str) -> Rr<u64> {
        let Some(p) = self.get(i) else {
            return Err(RpcError::type_error(format!("{name} is required")));
        };
        p.amount()
            .map_err(|e| RpcError::type_error(format!("Invalid amount for {name}: {e}")))
    }
    pub fn hash(&self, i: usize, name: &str) -> Rr<Hash32> {
        parse_hash(&self.str(i, name)?, name)
    }
}

pub fn parse_hash(s: &str, name: &str) -> Rr<Hash32> {
    if s.len() != 64 {
        return Err(RpcError::param(format!(
            "{name} must be of length 64 (not {})",
            s.len()
        )));
    }
    hex::decode(s)
        .ok()
        .and_then(|v| Hash32::try_from(v).ok())
        .ok_or_else(|| RpcError::param(format!("{name} must be hexadecimal string")))
}

/// One line of a transaction list, ready to be written.
#[derive(Clone, Debug)]
pub struct Row {
    pub entry: Entry,
    /// 0 for a transaction that is not in a block, negative for one that
    /// was replaced or conflicts with a confirmed one.
    pub confirmations: i64,
    /// Whether `entry.block` is on the main chain.
    pub in_chain: bool,
}

impl Core {
    fn label_of(&self, address: &str) -> String {
        self.wallet
            .as_ref()
            .and_then(|w| w.state().labels.get(address).cloned())
            .unwrap_or_default()
    }

    /// The wallet's lines on the main chain and its own unconfirmed
    /// transactions, oldest first.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .ledger
            .entries
            .iter()
            .map(|e| Row {
                entry: e.clone(),
                confirmations: self.confirmations(e.height),
                in_chain: true,
            })
            .collect();
        rows.sort_by_key(|r| r.entry.height);
        let Some(w) = &self.wallet else {
            return rows;
        };
        for p in w.pending() {
            let confirmations = match p.status {
                PendingStatus::Broadcast => 0,
                PendingStatus::Replaced { .. } | PendingStatus::Conflicted { .. } => -1,
                // Confirmed ones are in the ledger.
                PendingStatus::Confirmed { .. } => continue,
            };
            let time = self
                .ledger
                .meta
                .get(&hex::encode(p.txid))
                .map_or(0, |m| m.first_seen);
            for d in drafts(w, &p.tx, spends_own_coin(w, &p.tx) || confirmations < 0) {
                rows.push(Row {
                    entry: Entry {
                        txid: p.txid,
                        vout: d.vout,
                        kind: d.kind,
                        address: d.address,
                        amount: d.amount,
                        fee: (d.kind == Kind::Send).then_some(p.fee),
                        height: 0,
                        block: [0; 32],
                        time,
                        output: d.output.to_string(),
                    },
                    confirmations,
                    in_chain: false,
                });
            }
        }
        rows
    }

    /// One line as Bitcoin Core's `listtransactions` writes it.
    pub fn row_json(&self, row: &Row) -> Jv {
        let e = &row.entry;
        let maturity = self.cfg.network.params().reward_maturity;
        let category = match e.kind {
            Kind::Receive => "receive",
            Kind::Send => "send",
            Kind::Reward if !row.in_chain => "orphan",
            Kind::Reward if row.confirmations >= maturity as i64 => "generate",
            Kind::Reward => "immature",
        };
        let txid = hex::encode(e.txid);
        let meta = self.ledger.meta.get(&txid);
        let time = meta
            .map(|m| m.first_seen)
            .filter(|t| *t > 0)
            .unwrap_or(e.time);
        let mut fields: Vec<(String, Jv)> = vec![
            ("address".into(), e.address.clone().into()),
            ("category".into(), category.into()),
            (
                "amount".into(),
                if e.kind == Kind::Send {
                    Jv::debit(e.amount)
                } else {
                    Jv::amount(e.amount)
                },
            ),
            ("label".into(), self.label_of(&e.address).into()),
            ("vout".into(), e.vout.into()),
        ];
        if let (Kind::Send, Some(fee)) = (e.kind, e.fee) {
            fields.push(("fee".into(), Jv::debit(fee)));
        }
        fields.push((
            "confirmations".into(),
            Jv::Int(i128::from(row.confirmations)),
        ));
        // An unconfirmed transaction of the wallet: whether a node has it.
        if row.confirmations == 0
            && !row.in_chain
            && e.kind != Kind::Reward
            && let Some(b) = meta.and_then(|m| m.broadcast.as_ref())
        {
            fields.push(("broadcast".into(), b.name().into()));
            if let Some(detail) = b.detail() {
                fields.push(("broadcast_detail".into(), detail.to_string().into()));
            }
        }
        if e.kind == Kind::Reward {
            fields.push(("generated".into(), true.into()));
        }
        if row.confirmations == 0 && e.kind != Kind::Reward {
            fields.push(("trusted".into(), (e.kind == Kind::Send).into()));
        }
        if row.in_chain {
            fields.push(("blockhash".into(), hex::encode(e.block).into()));
            fields.push(("blockheight".into(), e.height.into()));
            fields.push(("blocktime".into(), e.time.into()));
        }
        fields.push(("txid".into(), txid.into()));
        fields.push(("time".into(), time.into()));
        fields.push(("timereceived".into(), time.into()));
        if let Some(c) = meta.and_then(|m| m.comment.clone()) {
            fields.push(("comment".into(), c.into()));
        }
        if let Some(t) = meta.and_then(|m| m.to.clone()) {
            fields.push(("to".into(), t.into()));
        }
        if e.kind == Kind::Send {
            fields.push(("abandoned".into(), false.into()));
        }
        if e.output != "pay" {
            fields.push(("output".into(), e.output.clone().into()));
        }
        Jv::Obj(fields)
    }

    /// The hash of the wallet-chain block at `height`.
    pub fn block_hash_at(&self, height: u64) -> Option<Hash32> {
        self.ledger.chain_hash(height).or_else(|| {
            self.source
                .verified_header(height)
                .ok()
                .flatten()
                .map(|h| h.hash())
        })
    }

    /// The height of `hash` if it is a block of the chain the wallet
    /// follows.
    fn main_height(&self, hash: &Hash32) -> Rr<Option<u64>> {
        if let Some(c) = self.ledger.chain.iter().find(|c| c.hash == *hash) {
            return Ok(Some(c.height));
        }
        // Older than the wallet's window: a node names the height, the
        // verified chain confirms it.
        for client in self.source.clients().unwrap_or_default() {
            if let Ok(Some(record)) = client.header_by_hash(hash) {
                let on = self
                    .source
                    .is_on_chain(record.header.height, hash)
                    .map_err(|e| RpcError::new(RPC_MISC_ERROR, e.to_string()))?;
                return Ok(on.then_some(record.header.height));
            }
        }
        Ok(None)
    }

    /// For a block that is neither on the chain nor recorded as abandoned:
    /// follows its parents, as a node serves them, down to the chain.
    fn fork_height_from_node(&self, hash: &Hash32) -> Option<u64> {
        let clients = self.source.clients().ok()?;
        let client = clients.first()?;
        let mut at = *hash;
        for _ in 0..2_000 {
            let record = client.header_by_hash(&at).ok()??;
            if self
                .source
                .is_on_chain(record.header.height, &at)
                .unwrap_or(false)
            {
                return Some(record.header.height);
            }
            at = record.header.prev;
        }
        None
    }
}

fn getwalletinfo(core: &Core, sh_unlocked_until: u64) -> Jv {
    let tip = core.wallet_tip();
    let addresses = core.address_use();
    let lookahead = core.cfg.lookahead;
    let waiting_for_keys =
        core.wallet.is_some() && core.ledger.restore_scan && !core.lookahead_is_whole();
    let mut warnings: Vec<Jv> = Vec::new();
    if lookahead > 0 && addresses.longest_unpaid_run >= lookahead {
        warnings.push(
            format!(
                "{} addresses in a row were handed out and never paid, and the look-ahead is {lookahead}: a wallet restored from the recovery phrase alone would not look beyond them. Restore with a lookahead above {}, or from a backup of the wallet file.",
                addresses.longest_unpaid_run, addresses.longest_unpaid_run
            )
            .into(),
        );
    }
    if waiting_for_keys && sh_unlocked_until == 0 {
        warnings.push(
            "the first scan of the chain needs more keys than the daemon has: unlock the wallet with walletpassphrase"
                .into(),
        );
    }
    let unbroadcast = core.unbroadcast();
    if unbroadcast > 0 {
        warnings.push(
            format!(
                "{unbroadcast} unconfirmed transaction(s) of the wallet are not known to be with a node; the daemon keeps handing them to the nodes (see broadcast in listtransactions)"
            )
            .into(),
        );
    }
    let txcount: HashSet<Hash32> = core.rows().iter().map(|r| r.entry.txid).collect();
    let scanning = if core.wallet.is_some() && core.scanning {
        let verified = core.status.as_ref().map_or(0, |s| s.tip.height);
        let done = core.wallet.as_ref().map_or(0, |w| w.next_height());
        obj! {
            "duration" => core.scan_started.map_or(0, |t| t.elapsed().as_secs()),
            "scanned_height" => done.saturating_sub(1),
            "target_height" => verified,
        }
    } else {
        Jv::Bool(false)
    };
    let nodes: Vec<Jv> = core
        .status
        .as_ref()
        .map(|s| {
            s.nodes
                .iter()
                .map(|n| {
                    obj! {
                        "url" => n.url.clone(),
                        "state" => if n.dropped.is_some() { "dropped" } else { "in_use" },
                        "reason" => n.dropped.clone(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    obj! {
        "walletname" => core.cfg.wallet.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        "walletversion" => 1u32,
        "format" => "qubiqoin-wallet",
        "network" => core.cfg.network.as_str(),
        "txcount" => txcount.len(),
        "keypoolsize" => core.keypool_size(Purpose::Receive),
        "keypoolsize_hd_internal" => core.keypool_size(Purpose::Change),
        "unlocked_until" => sh_unlocked_until,
        "paytxfee" => Jv::amount(core.tx_fee),
        "private_keys_enabled" => true,
        "avoid_reuse" => false,
        "scanning" => scanning,
        "descriptors" => false,
        "initialized" => core.wallet.is_some(),
        "lastprocessedblock" => match tip {
            Some(h) => obj! {
                "hash" => core.block_hash_at(h).map(hex::encode),
                "height" => h,
            },
            None => Jv::Null,
        },
        "mode" => mode_name(core.cfg.mode),
        "verified_height" => core.status.as_ref().map(|s| s.tip.height),
        "nodes" => nodes,
        "nodes_agreeing" => core.status.as_ref().map(|s| s.agreeing),
        "last_error" => core.last_error.clone(),
        "lookahead" => lookahead,
        "addresses" => obj! {
            "handed_out" => addresses.handed_out,
            "paid_up_to" => addresses.paid_up_to,
            "longest_unpaid_run" => addresses.longest_unpaid_run,
        },
        "first_scan" => obj! {
            "active" => core.wallet.is_some() && core.ledger.restore_scan,
            "waiting_for_keys" => waiting_for_keys,
        },
        "unbroadcast" => unbroadcast,
        "maxfeerate" => Jv::amount(core.cfg.max_fee_rate),
        "warnings" => warnings,
    }
}

fn getnewaddress(core: &mut Core, label: Option<String>) -> Rr<Jv> {
    let w = core.wallet_mut()?;
    let address = match w.new_address(label.as_deref().filter(|l| !l.is_empty())) {
        Ok(a) => a,
        Err(qubiqoin_wallet_core::WalletError::Refused(_)) => {
            return Err(RpcError::new(
                crate::error::RPC_WALLET_KEYPOOL_RAN_OUT,
                "Error: Keypool ran out, please call walletpassphrase (or keypoolrefill while unlocked) first",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    // The address is handed out only once it is recorded as handed out.
    core.save()?;
    Ok(address.encode().into())
}

/// An address or a Q-ID name as a destination: `(commitment, address,
/// name)`. A name must be active: a name in its grace period or without a
/// record resolves to nothing.
pub fn resolve_destination(core: &Core, text: &str) -> Rr<(Hash32, String, Option<String>)> {
    if let Some(name) = text.strip_suffix(".q") {
        if !qubiqoin_core::names::is_valid_name(name.as_bytes()) {
            return Err(RpcError::address(format!("Invalid Q-ID name: {text}")));
        }
        let resolved = core
            .source
            .resolve_name(name.as_bytes())
            .map_err(|e| RpcError::new(RPC_MISC_ERROR, format!("cannot resolve {text}: {e}")))?;
        // A payment never rests on an expiry a node merely claimed.
        if !resolved.expiry_derived {
            return Err(RpcError::address(format!(
                "Invalid address: the name {text} could not be verified: the expiry of its record is only what a node says"
            )));
        }
        let why = match resolved.state {
            NameStatus::Active => None,
            NameStatus::Grace => Some("it has expired and is in its grace period"),
            NameStatus::Available => Some("it is not registered"),
            NameStatus::OpeningSoon => Some("registration has not opened yet"),
        };
        return match (resolved.target, why) {
            (Some(target), None) => Ok((
                target,
                Address::new(core.cfg.network, target).encode(),
                Some(name.to_string()),
            )),
            (_, why) => Err(RpcError::address(format!(
                "Invalid address: the name {text} does not resolve: {}",
                why.unwrap_or("it has no target")
            ))),
        };
    }
    match Address::decode(text) {
        Ok(a) if a.network == core.cfg.network => Ok((a.commitment, a.encode(), None)),
        Ok(a) => Err(RpcError::address(format!(
            "Invalid address: it is a {} address and this wallet is on {}",
            a.network.as_str(),
            core.cfg.network.as_str()
        ))),
        Err(_) => Err(RpcError::address("Invalid address")),
    }
}

fn getaddressinfo(core: &Core, text: &str) -> Rr<Jv> {
    let (commitment, address, name) = resolve_destination(core, text)?;
    let owner = core.wallet.as_ref().and_then(|w| w.owner_of(&commitment));
    let path = match owner {
        Some(Owner::Key(p)) => Some(p),
        _ => None,
    };
    let label = core.label_of(&address);
    let mut out = obj! {
        "address" => address.clone(),
        "scriptPubKey" => hex::encode(commitment),
        "ismine" => path.is_some(),
        "iswatchonly" => matches!(owner, Some(Owner::Watch | Owner::Contract { .. })),
        "solvable" => path.is_some(),
        "isscript" => false,
        "ischange" => path.is_some_and(|p| p.purpose == Purpose::Change),
        "label" => label.clone(),
        "labels" => if label.is_empty() { Vec::new() } else { vec![Jv::from(label)] },
    };
    if let Some(p) = path {
        out = out.with("purpose", p.purpose.as_str()).with(
            "hdkeypath",
            format!("m/{}'/{}'/{}'", p.account, p.purpose.code(), p.index),
        );
    }
    if let Some(n) = name {
        out = out.with("name", format!("{n}.q"));
    }
    Ok(out)
}

fn getbalance(core: &Core, minconf: u64) -> Jv {
    if minconf == 0 {
        return Jv::amount(core.balances().0);
    }
    // Compared as unsigned numbers: no count of confirmations is so large
    // that it turns negative.
    let sum: u64 = core
        .coins()
        .iter()
        .filter(|o| u64::try_from(core.confirmations(o.height)).is_ok_and(|c| c >= minconf))
        .map(|o| o.output.value())
        .sum();
    Jv::amount(sum)
}

fn getbalances(core: &Core) -> Jv {
    let (trusted, immature, names) = core.balances();
    obj! {
        "mine" => obj! {
            "trusted" => Jv::amount(trusted),
            "untrusted_pending" => Jv::amount(0),
            "immature" => Jv::amount(immature),
            "names" => Jv::amount(names),
        },
        "lastprocessedblock" => match core.wallet_tip() {
            Some(h) => obj! {
                "hash" => core.block_hash_at(h).map(hex::encode),
                "height" => h,
            },
            None => Jv::Null,
        },
    }
}

fn listunspent(core: &Core, minconf: u64, maxconf: u64, addresses: Option<Vec<String>>) -> Rr<Jv> {
    let filter: Option<HashSet<String>> = match addresses {
        Some(list) => {
            let mut set = HashSet::new();
            for a in list {
                let decoded = Address::decode_for(core.cfg.network, &a)
                    .map_err(|_| RpcError::address(format!("Invalid address: {a}")))?;
                if !set.insert(decoded.encode()) {
                    return Err(RpcError::param(format!(
                        "Invalid parameter, duplicated address: {a}"
                    )));
                }
            }
            Some(set)
        }
        None => None,
    };
    let Some(w) = &core.wallet else {
        return Ok(Jv::Arr(Vec::new()));
    };
    let wanted = |address: &str| filter.as_ref().is_none_or(|f| f.contains(address));
    // Coins of a send that is being signed are reserved: they are listed,
    // and marked as not spendable right now.
    let reserved: HashSet<OutPoint> = w
        .state()
        .psqt_sessions
        .iter()
        .filter_map(|s| qubiqoin_wallet_core::Psqt::from_base64(&s.psqt).ok())
        .flat_map(|p| p.tx.inputs)
        .collect();
    let mut out = Vec::new();
    for o in core.coins() {
        let confirmations = core.confirmations(o.height);
        let Some(commitment) = o.output.commitment() else {
            continue;
        };
        let address = Address::new(core.cfg.network, *commitment).encode();
        // Compared as unsigned numbers (a count above 2^63 is not a
        // negative one).
        let in_range = u64::try_from(confirmations).is_ok_and(|c| c >= minconf && c <= maxconf);
        if !in_range || !wanted(&address) {
            continue;
        }
        let mut item = obj! {
            "txid" => hex::encode(o.outpoint.txid),
            "vout" => o.outpoint.index,
            "address" => address.clone(),
            "label" => core.label_of(&address),
            "scriptPubKey" => hex::encode(commitment),
            "amount" => Jv::amount(o.output.value()),
            "confirmations" => Jv::Int(i128::from(confirmations)),
            "spendable" => !reserved.contains(&o.outpoint),
            "solvable" => true,
            "safe" => true,
        };
        if o.reward {
            item = item.with("generated", true);
        }
        out.push(item);
    }
    if minconf == 0 {
        for (txid, vout, commitment, value) in core.pending_own_outputs() {
            let address = Address::new(core.cfg.network, commitment).encode();
            if !wanted(&address) {
                continue;
            }
            out.push(obj! {
                "txid" => hex::encode(txid),
                "vout" => vout,
                "address" => address.clone(),
                "label" => core.label_of(&address),
                "scriptPubKey" => hex::encode(commitment),
                "amount" => Jv::amount(value),
                "confirmations" => 0u32,
                // The wallet spends its change once it is in a block.
                "spendable" => false,
                "solvable" => true,
                "safe" => true,
            });
        }
    }
    Ok(Jv::Arr(out))
}

fn listtransactions(core: &Core, label: Option<String>, count: u64, skip: u64) -> Jv {
    let rows: Vec<Row> = core
        .rows()
        .into_iter()
        .filter(|r| match label.as_deref() {
            None | Some("*") => true,
            Some(l) => core.label_of(&r.entry.address) == l,
        })
        .collect();
    let end = rows.len().saturating_sub(skip as usize);
    let start = end.saturating_sub(count as usize);
    Jv::Arr(
        rows.get(start..end)
            .unwrap_or(&[])
            .iter()
            .map(|r| core.row_json(r))
            .collect(),
    )
}

fn listsinceblock(
    core: &Core,
    blockhash: Option<Hash32>,
    target_confirmations: u64,
    include_removed: bool,
) -> Rr<Jv> {
    if target_confirmations < 1 {
        return Err(RpcError::param("Invalid parameter"));
    }
    let rows = core.rows();
    // Lines after this height are listed; `None` lists everything.
    let mut since: Option<u64> = None;
    let mut removed: Vec<Jv> = Vec::new();
    if let Some(hash) = blockhash.filter(|h| *h != [0u8; 32]) {
        if let Some(height) = core.main_height(&hash)? {
            since = Some(height);
        } else if let Some((branch, fork)) = core.ledger.stale_branch(&hash) {
            since = Some(fork);
            if include_removed {
                for block in branch {
                    for e in &block.entries {
                        // A transaction that is in the chain again is shown
                        // as it is now.
                        let now = rows.iter().find(|r| {
                            r.in_chain
                                && r.entry.txid == e.txid
                                && r.entry.vout == e.vout
                                && r.entry.kind == e.kind
                        });
                        removed.push(match now {
                            Some(r) => core.row_json(r),
                            None => core.row_json(&Row {
                                entry: e.clone(),
                                confirmations: 0,
                                in_chain: false,
                            }),
                        });
                    }
                }
            }
        } else if let Some(fork) = core.fork_height_from_node(&hash) {
            // A block of a branch this daemon never followed: nothing of
            // it was ever reported, so nothing is removed.
            since = Some(fork);
        } else {
            return Err(RpcError::new(RPC_INVALID_ADDRESS_OR_KEY, "Block not found"));
        }
    }
    let transactions: Vec<Jv> = rows
        .iter()
        .filter(|r| !r.in_chain || since.is_none_or(|s| r.entry.height > s))
        .map(|r| core.row_json(r))
        .collect();
    let lastblock = core
        .wallet_tip()
        .and_then(|tip| (tip + 1).checked_sub(target_confirmations))
        .and_then(|h| core.block_hash_at(h))
        .unwrap_or([0u8; 32]);
    let mut out = obj! {"transactions" => transactions};
    if include_removed {
        out = out.with("removed", removed);
    }
    Ok(out.with("lastblock", hex::encode(lastblock)))
}

fn gettransaction(core: &Core, txid: &Hash32) -> Rr<Jv> {
    let mut rows: Vec<Row> = core
        .rows()
        .into_iter()
        .filter(|r| r.entry.txid == *txid)
        .collect();
    if rows.is_empty() {
        // Only in an abandoned block: known, and not in the chain.
        for block in &core.ledger.stale {
            for e in block.entries.iter().filter(|e| e.txid == *txid) {
                rows.push(Row {
                    entry: e.clone(),
                    confirmations: 0,
                    in_chain: false,
                });
            }
        }
        // The same line can be in several abandoned blocks.
        let mut seen = HashSet::new();
        rows.retain(|r| seen.insert((r.entry.vout, r.entry.kind as u8)));
    }
    let Some(first) = rows.first().cloned() else {
        return Err(RpcError::new(
            RPC_INVALID_ADDRESS_OR_KEY,
            "Invalid or non-wallet transaction id",
        ));
    };
    let mut net: i128 = 0;
    let mut fee: Option<u64> = None;
    let mut details = Vec::new();
    for r in &rows {
        let e = &r.entry;
        match e.kind {
            Kind::Send => {
                net -= i128::from(e.amount);
                fee = fee.or(e.fee);
            }
            Kind::Receive | Kind::Reward => net += i128::from(e.amount),
        }
        let line = core.row_json(r);
        // The per-output part of the line.
        if let Jv::Obj(fields) = line {
            details.push(Jv::Obj(
                fields
                    .into_iter()
                    .filter(|(k, _)| {
                        matches!(
                            k.as_str(),
                            "address"
                                | "category"
                                | "amount"
                                | "label"
                                | "vout"
                                | "fee"
                                | "abandoned"
                                | "output"
                        )
                    })
                    .collect(),
            ));
        }
    }
    let key = hex::encode(txid);
    let meta = core.ledger.meta.get(&key);
    let time = meta
        .map(|m| m.first_seen)
        .filter(|t| *t > 0)
        .unwrap_or(first.entry.time);
    let mut out = obj! {"amount" => Jv::Amount(net)};
    if let Some(f) = fee {
        out = out.with("fee", Jv::debit(f));
    }
    out = out.with("confirmations", Jv::Int(i128::from(first.confirmations)));
    if first.confirmations == 0
        && !first.in_chain
        && let Some(b) = meta.and_then(|m| m.broadcast.as_ref())
    {
        out = out.with("broadcast", b.name());
        if let Some(detail) = b.detail() {
            out = out.with("broadcast_detail", detail.to_string());
        }
    }
    if first.entry.kind == Kind::Reward {
        out = out.with("generated", true);
    }
    if first.in_chain {
        out = out
            .with("blockhash", hex::encode(first.entry.block))
            .with("blockheight", first.entry.height)
            .with("blocktime", first.entry.time);
    }
    out = out
        .with("txid", key)
        .with("time", time)
        .with("timereceived", time);
    if let Some(c) = meta.and_then(|m| m.comment.clone()) {
        out = out.with("comment", c);
    }
    if let Some(t) = meta.and_then(|m| m.to.clone()) {
        out = out.with("to", t);
    }
    out = out.with("details", details);
    // The transaction itself, where there is one (a reward has none).
    if first.entry.kind != Kind::Reward {
        let tx = core
            .wallet
            .as_ref()
            .and_then(|w| w.pending().iter().find(|p| p.txid == *txid))
            .map(|p| p.tx.clone())
            .or_else(|| core.source.transaction(txid).ok().flatten());
        if let Some(tx) = tx {
            out = out
                .with("size", tx.size())
                .with("inputs", tx.inputs.len())
                .with("hex", hex::encode(tx.to_bytes()));
        }
    }
    Ok(out)
}

fn settxfee(core: &mut Core, rate: u64) -> Rr<Jv> {
    if rate > 0 {
        // The bounds are what this software knows, not what a node says:
        // the relay minimum of the mempool policy, and the operator's
        // `maxfeerate`.
        let floor = crate::config::DEFAULT_RELAY_FEE_RATE;
        if rate < floor {
            return Err(RpcError::param(format!(
                "txfee cannot be less than min relay tx fee ({})",
                Jv::amount(floor).to_json_string()
            )));
        }
        if rate > core.cfg.max_fee_rate {
            return Err(RpcError::param(format!(
                "txfee cannot be more than maxfeerate ({}); raise maxfeerate to pay more",
                Jv::amount(core.cfg.max_fee_rate).to_json_string()
            )));
        }
    }
    core.tx_fee = rate;
    Ok(true.into())
}

/// Where `backupwallet "destination"` writes. With `backupdir` configured
/// the destination is a file name inside that directory and nothing else;
/// without it, any path the daemon's user may write (as in Bitcoin Core).
fn backup_destination(core: &Core, destination: &str) -> Rr<std::path::PathBuf> {
    if destination.is_empty() {
        return Err(RpcError::param("destination must not be empty"));
    }
    let Some(dir) = &core.cfg.backup_dir else {
        return Ok(std::path::PathBuf::from(destination));
    };
    let name = std::path::Path::new(destination);
    let is_plain_name = name.components().count() == 1
        && matches!(
            name.components().next(),
            Some(std::path::Component::Normal(_))
        )
        && !destination.contains(['/', '\\', ':']);
    if !is_plain_name {
        return Err(RpcError::param(
            "this daemon writes backups into its backup directory only: give a file name, not a path",
        ));
    }
    Ok(dir.join(name))
}

fn backupwallet(core: &Core, destination: &str) -> Rr<Jv> {
    let destination = backup_destination(core, destination)?;
    let bytes = qubiqoin_wallet_core::file::read_file(&core.cfg.wallet).map_err(|e| {
        RpcError::new(
            RPC_WALLET_ERROR,
            format!("Error: Wallet backup failed! {e}"),
        )
    })?;
    // The destination itself is created, and only if nothing is there:
    // no other file is touched.
    qubiqoin_wallet_core::file::write_new(&destination, &bytes).map_err(|e| {
        RpcError::new(
            RPC_WALLET_ERROR,
            format!("Error: Wallet backup failed! {e}"),
        )
    })?;
    Ok(Jv::Null)
}

/// `rescanblockchain ( start_height )`: scans the chain again, as after a
/// restore. Returns at once; `getwalletinfo` shows the progress.
fn rescanblockchain(core: &mut Core, start: Option<u64>) -> Rr<Jv> {
    let w = core.wallet_ref()?;
    let birthday = w.state().birthday;
    let tip = core.status.as_ref().map(|s| s.tip.height);
    let from = start.unwrap_or(birthday);
    if tip.is_some_and(|t| from > t) {
        return Err(RpcError::param(
            "Invalid start_height: it is above the tip of the chain",
        ));
    }
    core.scan_again(Some(from));
    core.save()?;
    Ok(obj! {
        "start_height" => from,
        "stop_height" => tip,
    })
}

/// Runs one method.
pub async fn dispatch(sh: &Arc<Shared>, method: &str, params: Vec<Param>) -> Rr<Jv> {
    let a = Args(&params);
    match method {
        "help" => {
            a.max(1, method)?;
            crate::help::help(a.opt_str(0, "command")?.as_deref())
        }
        "stop" => {
            a.max(0, method)?;
            let _ = sh.stop.send(true);
            Ok("QUBIQOIN wallet daemon stopping".into())
        }
        "getwalletinfo" => {
            a.max(0, method)?;
            let until = if sh.is_unlocked() {
                sh.unlocked_until.load(Ordering::SeqCst)
            } else {
                0
            };
            sh.engine.call(move |c| getwalletinfo(c, until)).await
        }
        "getnewaddress" => {
            a.max(2, method)?;
            let label = a.opt_str(0, "label")?;
            if label.as_deref() == Some("*") {
                return Err(RpcError::new(
                    crate::error::RPC_WALLET_ERROR,
                    "Invalid label name",
                ));
            }
            let out = sh.engine.call(move |c| getnewaddress(c, label)).await?;
            crate::send::refill_if_low(sh).await;
            out
        }
        "getaddressinfo" => {
            a.max(1, method)?;
            let address = a.str(0, "address")?;
            sh.engine.call(move |c| getaddressinfo(c, &address)).await?
        }
        "getbalance" => {
            a.max(4, method)?;
            if let Some(d) = a.opt_str(0, "dummy")?
                && d != "*"
            {
                return Err(RpcError::new(
                    RPC_METHOD_DEPRECATED,
                    "dummy first argument must be excluded or set to \"*\".",
                ));
            }
            let minconf = a.opt_u64(1, "minconf")?.unwrap_or(0);
            sh.engine.call(move |c| getbalance(c, minconf)).await
        }
        "getbalances" => {
            a.max(0, method)?;
            sh.engine.call(|c| getbalances(c)).await
        }
        "listunspent" => {
            a.max(5, method)?;
            let minconf = a.opt_u64(0, "minconf")?.unwrap_or(1);
            let maxconf = a.opt_u64(1, "maxconf")?.unwrap_or(9_999_999);
            let addresses = match a.get(2) {
                None => None,
                Some(p) => {
                    let items = p
                        .array()
                        .ok_or_else(|| RpcError::type_error("addresses must be an array"))?;
                    let mut list = Vec::with_capacity(items.len());
                    for item in items {
                        list.push(item.str().ok_or_else(|| {
                            RpcError::type_error("addresses must be an array of strings")
                        })?);
                    }
                    Some(list)
                }
            };
            sh.engine
                .call(move |c| listunspent(c, minconf, maxconf, addresses))
                .await?
        }
        "listtransactions" => {
            a.max(4, method)?;
            let label = a.opt_str(0, "label")?;
            let count = a.opt_u64(1, "count")?.unwrap_or(10);
            let skip = a.opt_u64(2, "skip")?.unwrap_or(0);
            sh.engine
                .call(move |c| listtransactions(c, label, count, skip))
                .await
        }
        "listsinceblock" => {
            a.max(4, method)?;
            let blockhash = match a.opt_str(0, "blockhash")? {
                Some(s) if !s.is_empty() => Some(parse_hash(&s, "blockhash")?),
                _ => None,
            };
            let target = a.opt_u64(1, "target_confirmations")?.unwrap_or(1);
            let include_removed = a.opt_bool(3, "include_removed")?.unwrap_or(true);
            sh.engine
                .call(move |c| listsinceblock(c, blockhash, target, include_removed))
                .await?
        }
        "gettransaction" => {
            a.max(3, method)?;
            let txid = a.hash(0, "txid")?;
            sh.engine.call(move |c| gettransaction(c, &txid)).await?
        }
        "settxfee" => {
            a.max(1, method)?;
            let rate = a.amount(0, "amount")?;
            sh.engine.call(move |c| settxfee(c, rate)).await?
        }
        "backupwallet" => {
            a.max(1, method)?;
            let destination = a.str(0, "destination")?;
            sh.engine
                .call(move |c| backupwallet(c, &destination))
                .await?
        }
        "rescanblockchain" => {
            a.max(2, method)?;
            let start = a.opt_u64(0, "start_height")?;
            if a.get(1).is_some() {
                return Err(RpcError::param(
                    "Invalid parameter: a scan always runs to the tip of the chain; stop_height cannot be given",
                ));
            }
            sh.engine.call(move |c| rescanblockchain(c, start)).await?
        }
        "walletpassphrase"
        | "walletlock"
        | "keypoolrefill"
        | "abandontransaction"
        | "bumpfee"
        | "sendtoaddress"
        | "sendmany"
        | "walletcreatefundedpsqt"
        | "walletprocesspsqt"
        | "finalizepsqt"
        | "combinepsqt"
        | "decodepsqt"
        | "name_register"
        | "name_pending"
        | "name_update"
        | "name_transfer"
        | "name_renew"
        | "name_list"
        | "lockunspent" => crate::send::dispatch(sh, method, &a).await,
        _ => Err(RpcError::new(RPC_METHOD_NOT_FOUND, "Method not found")),
    }
}
