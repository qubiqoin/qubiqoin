//! The wallet's state and the loop that keeps it up to date.
//!
//! One thread owns the [`Core`]: the watch-only wallet (every address, coin
//! and pending transaction, and no key), the [`Ledger`] and the
//! [`NodeSource`]. JSON-RPC handlers hand it closures and wait for the
//! answer; between two closures it looks at the node and scans what is new.
//! Nothing here signs: signatures are made on the signer's thread
//! ([`crate::signer`]), so a withdrawal that signs for many seconds does not
//! keep a balance query waiting.
//!
//! Files in the data directory:
//!
//! | File | Content |
//! |---|---|
//! | `wallet-state.qbq` | the watch-only wallet: addresses, coins, pending transactions, labels, the salts of name pre-commitments. No key and no phrase |
//! | `state.key` | the key `wallet-state.qbq` is sealed with. It lies beside the file it opens, so it protects nothing from someone who can read the directory; it is there because the wallet file format is always sealed, and it makes a damaged or exchanged state file detectable |
//! | `ledger.json` | one line per received and sent output, abandoned blocks, `name_register` jobs |
//! | `headers.dat` | the verified header chain |
//! | `.cookie` | the authentication cookie, while the daemon runs |

use crate::config::Config;
use crate::error::{
    RPC_CLIENT_IN_INITIAL_DOWNLOAD, RPC_MISC_ERROR, RPC_WALLET_ERROR, RpcError, Rr,
};
use crate::ledger::Ledger;
use qubiqoin_client::private_file::write_private;
use qubiqoin_client::{Mode, NodeSource, NodeSourceOptions, SyncStatus};
use qubiqoin_core::Hash32;
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::chain::{SourceError, SourceResult};
use qubiqoin_wallet_core::keys::Purpose;
use qubiqoin_wallet_core::state::{OwnedOutput, Owner, PendingStatus};
use qubiqoin_wallet_core::wallet::{Wallet, WalletOptions, WatchOnlyExport};
use qubiqoin_wallet_core::{ChainSource, ChainTip, FeeEstimate, NameInfo, Psqt};
use rand_core::RngCore;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub const STATE_FILE: &str = "wallet-state.qbq";
pub const STATE_KEY_FILE: &str = "state.key";
pub const LEDGER_FILE: &str = "ledger.json";
pub const HEADERS_FILE: &str = "headers.dat";

/// Blocks scanned in one step. Between two steps the engine answers
/// requests, so a long first scan does not make the daemon deaf.
pub const SCAN_CHUNK: u64 = 200;
/// Keys of the Q-ID chain kept ready.
pub const NAME_KEYPOOL: u32 = 5;
/// Label prefix of the stored PSQTs that reserve the coins of a send that
/// is being signed.
pub const SEND_RESERVATION: &str = "walletd-send";

/// How many keys of each chain the watch-only wallet should hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyNeeds {
    pub receive: u32,
    pub change: u32,
    pub name: u32,
    /// Whether half of the pool of some chain is used up (or there is no
    /// wallet yet): time to ask the signing wallet for more keys.
    pub refill: bool,
}

/// A chain source whose tip is not above `cap`: lets the wallet scan a
/// long chain in steps.
struct Capped<'a> {
    inner: &'a NodeSource,
    cap: u64,
}

impl ChainSource for Capped<'_> {
    fn tip(&self) -> SourceResult<ChainTip> {
        let tip = self.inner.tip()?;
        if tip.height <= self.cap {
            return Ok(tip);
        }
        match self.inner.header(self.cap)? {
            Some(h) => Ok(ChainTip {
                height: self.cap,
                hash: h.hash(),
            }),
            None => Ok(tip),
        }
    }
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        if height > self.cap {
            return Ok(None);
        }
        self.inner.header(height)
    }
    fn headers(&self, from: u64, count: u32) -> SourceResult<Vec<BlockHeader>> {
        let room = self.cap.saturating_add(1).saturating_sub(from);
        let count = u64::from(count).min(room) as u32;
        self.inner.headers(from, count)
    }
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        self.inner.filter(height)
    }
    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        self.inner.block(height)
    }
    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>> {
        self.inner.payouts(height)
    }
    fn utxo(&self, outpoint: &OutPoint) -> SourceResult<Option<Utxo>> {
        self.inner.utxo(outpoint)
    }
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        self.inner.submit_tx(tx)
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        self.inner.fee_estimate()
    }
    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>> {
        self.inner.name_record(name)
    }
}

/// A chain source for recording a transaction that a node has taken
/// already: `submit_tx` succeeds without sending anything.
struct AlreadySent;

fn not_used<T>() -> SourceResult<T> {
    Err(SourceError::Unavailable(
        "this source only records a sent transaction".into(),
    ))
}

impl ChainSource for AlreadySent {
    fn tip(&self) -> SourceResult<ChainTip> {
        not_used()
    }
    fn header(&self, _: u64) -> SourceResult<Option<BlockHeader>> {
        not_used()
    }
    fn filter(&self, _: u64) -> SourceResult<Option<Vec<u8>>> {
        not_used()
    }
    fn block(&self, _: u64) -> SourceResult<Option<Block>> {
        not_used()
    }
    fn payouts(&self, _: u64) -> SourceResult<Option<Vec<Payout>>> {
        not_used()
    }
    fn utxo(&self, _: &OutPoint) -> SourceResult<Option<Utxo>> {
        not_used()
    }
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        Ok(tx.txid())
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        not_used()
    }
    fn name_record(&self, _: &[u8]) -> SourceResult<Option<NameInfo>> {
        not_used()
    }
}

/// What a send was planned as, kept until it is signed.
#[derive(Clone, Debug)]
pub struct Planned {
    pub psqt: Psqt,
    pub fee: u64,
    pub size: usize,
    pub ceiling: u64,
    pub inputs: usize,
}

pub struct Core {
    pub cfg: Arc<Config>,
    pub source: Arc<NodeSource>,
    /// The watch-only wallet. `None` until the first `walletpassphrase`
    /// gave the daemon its key list.
    pub wallet: Option<Wallet>,
    pub ledger: Ledger,
    pub status: Option<SyncStatus>,
    /// The wallet has not reached the verified tip yet.
    pub scanning: bool,
    pub scan_started: Option<Instant>,
    pub last_error: Option<String>,
    /// `settxfee`: qubit per 1000 bytes, or 0 for the node's estimate.
    pub tx_fee: u64,
    state_key: Zeroizing<String>,
}

impl Core {
    fn path(&self, name: &str) -> PathBuf {
        self.cfg.datadir.join(name)
    }

    /// Opens the state in the data directory (creating the directory and
    /// the state key if they are missing).
    pub fn open(cfg: Arc<Config>) -> Result<Self, String> {
        std::fs::create_dir_all(&cfg.datadir)
            .map_err(|e| format!("cannot create {}: {}", cfg.datadir.display(), e.kind()))?;
        let key_path = cfg.datadir.join(STATE_KEY_FILE);
        let state_key = match std::fs::read_to_string(&key_path) {
            Ok(k) if k.trim().len() == 64 => Zeroizing::new(k.trim().to_string()),
            Ok(_) => return Err(format!("{} is damaged", key_path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut raw = Zeroizing::new([0u8; 32]);
                rand_core::OsRng
                    .try_fill_bytes(raw.as_mut())
                    .map_err(|_| "the operating system random number generator failed")?;
                let key = Zeroizing::new(hex::encode(raw.as_ref()));
                write_private(&key_path, key.as_bytes())
                    .map_err(|e| format!("cannot write {}: {e}", key_path.display()))?;
                key
            }
            Err(e) => return Err(format!("cannot read {}: {}", key_path.display(), e.kind())),
        };
        let source = NodeSource::new(
            cfg.network,
            &cfg.nodes,
            cfg.mode,
            NodeSourceOptions {
                header_file: Some(cfg.datadir.join(HEADERS_FILE)),
                ..NodeSourceOptions::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let state_path = cfg.datadir.join(STATE_FILE);
        let wallet = if state_path.exists() {
            let w = Wallet::open(&state_path, &state_key, None)
                .map_err(|e| format!("{}: {e}", state_path.display()))?;
            if !w.is_watch_only() || w.network() != cfg.network {
                return Err(format!(
                    "{} is not this daemon's state for {}",
                    state_path.display(),
                    cfg.network.as_str()
                ));
            }
            Some(w)
        } else {
            None
        };
        let ledger_path = cfg.datadir.join(LEDGER_FILE);
        let ledger = match (Ledger::load(&ledger_path)?, &wallet) {
            (Some(l), Some(w)) if l.wallet_id == hex::encode(w.wallet_id()) => l,
            (Some(_), Some(_)) => {
                return Err(format!(
                    "{} belongs to another wallet",
                    ledger_path.display()
                ));
            }
            (_, Some(w)) => Ledger::new(&w.wallet_id()),
            (_, None) => Ledger::default(),
        };
        let mut core = Self {
            cfg,
            source: Arc::new(source),
            wallet,
            ledger,
            status: None,
            scanning: true,
            scan_started: None,
            last_error: None,
            tx_fee: 0,
            state_key,
        };
        core.configure_wallet();
        // A send that was being signed when the daemon stopped left its
        // coins reserved; nothing is signing now.
        core.release_reservations();
        Ok(core)
    }

    fn configure_wallet(&mut self) {
        if let (Some(w), Some(max)) = (self.wallet.as_mut(), self.cfg.max_tx_fee) {
            w.settings_mut().fee_ceiling = max;
        }
    }

    fn release_reservations(&mut self) {
        let Some(w) = self.wallet.as_mut() else {
            return;
        };
        let stale: Vec<Hash32> = w
            .state()
            .psqt_sessions
            .iter()
            .filter(|s| s.label.starts_with(SEND_RESERVATION))
            .filter_map(|s| Psqt::from_base64(&s.psqt).ok())
            .map(|p| p.txid())
            .collect();
        for txid in stale {
            w.drop_psqt(&txid);
        }
    }

    pub fn wallet_ref(&self) -> Rr<&Wallet> {
        self.wallet.as_ref().ok_or_else(no_keys)
    }

    pub fn wallet_mut(&mut self) -> Rr<&mut Wallet> {
        self.wallet.as_mut().ok_or_else(no_keys)
    }

    /// Height of the last block the wallet scanned.
    pub fn wallet_tip(&self) -> Option<u64> {
        self.wallet.as_ref().and_then(Wallet::height)
    }

    pub fn save(&mut self) -> Rr<()> {
        if let Some(w) = &self.wallet {
            w.save()?;
            self.ledger
                .save(&self.path(LEDGER_FILE))
                .map_err(|e| RpcError::new(RPC_WALLET_ERROR, e))?;
        }
        Ok(())
    }

    /// How many keys the watch-only wallet should hold on each chain: the
    /// configured pool beyond the highest key that was handed out or paid.
    pub fn key_needs(&self) -> KeyNeeds {
        self.key_needs_for(self.cfg.keypool)
    }

    /// As [`Core::key_needs`], for a pool of `pool` unused keys.
    pub fn key_needs_for(&self, pool: u32) -> KeyNeeds {
        let Some(w) = &self.wallet else {
            return KeyNeeds {
                receive: pool,
                change: pool,
                name: NAME_KEYPOOL,
                refill: true,
            };
        };
        let keys = &w.state().keys;
        let want = |purpose: Purpose, pool: u32| -> (u32, bool) {
            let top = keys
                .iter()
                .filter(|k| k.path.purpose == purpose && (k.used || k.issued))
                .map(|k| k.path.index + 1)
                .max()
                .unwrap_or(0);
            let have = keys.iter().filter(|k| k.path.purpose == purpose).count() as u32;
            let want = top.saturating_add(pool);
            // Refilled when half of the pool is used up.
            let low = top.saturating_add((pool / 2).max(1));
            (want.max(have), have < low)
        };
        let (receive, a) = want(Purpose::Receive, pool);
        let (change, b) = want(Purpose::Change, pool);
        let (name, c) = want(Purpose::Name, NAME_KEYPOOL);
        KeyNeeds {
            receive,
            change,
            name,
            refill: a || b || c,
        }
    }

    /// Keys of the receive chain that were not handed out yet.
    pub fn keypool_size(&self, purpose: Purpose) -> usize {
        self.wallet.as_ref().map_or(0, |w| {
            w.state()
                .keys
                .iter()
                .filter(|k| k.path.purpose == purpose && !k.used && !k.issued)
                .count()
        })
    }

    /// Takes a key list from the signing wallet: creates the watch-only
    /// wallet from it, or adds its keys. Returns how many keys were added.
    pub fn apply_keys(
        &mut self,
        export: &WatchOnlyExport,
        birthday: u64,
        gap_limit: u32,
    ) -> Rr<usize> {
        if export.network != self.cfg.network {
            return Err(RpcError::wallet(
                "the wallet file is for another network than the daemon",
            ));
        }
        let added = match self.wallet.as_mut() {
            Some(w) => {
                if w.wallet_id() != export.wallet_id {
                    return Err(RpcError::wallet(
                        "the state in the data directory belongs to another wallet file",
                    ));
                }
                w.extend_watch_only(export)?
            }
            None => {
                let mut w = Wallet::create_watch_only(
                    export,
                    WalletOptions {
                        account: export.account,
                        birthday,
                        gap_limit,
                    },
                )?;
                // The key is 256 random bits; a slow password hash adds
                // nothing to it.
                w.save_as(&self.path(STATE_FILE), &self.state_key, Argon2Params::TEST)?;
                self.ledger = Ledger::new(&w.wallet_id());
                let n = w.state().keys.len();
                self.wallet = Some(w);
                self.configure_wallet();
                self.scanning = true;
                n
            }
        };
        self.save()?;
        Ok(added)
    }

    fn note_error(&mut self, e: impl ToString) {
        let text = e.to_string();
        if self.last_error.as_deref() != Some(text.as_str()) {
            tracing::warn!("{text}");
        }
        self.last_error = Some(text);
    }

    /// One look at the node and one scan step. Returns whether there is
    /// more to scan right away.
    pub fn tick(&mut self) -> bool {
        let status = match self.source.refresh() {
            Ok(s) => s,
            Err(e) => {
                self.note_error(format!("node: {e}"));
                return false;
            }
        };
        let tip = status.tip.height;
        if status.usable == 0 {
            self.note_error("every node was dropped: no chain data can be fetched");
        }
        self.status = Some(status);
        let source = self.source.clone();
        let Some(wallet) = self.wallet.as_mut() else {
            return false;
        };
        let before = wallet.state().scan.clone();
        let cap = wallet.next_height().saturating_add(SCAN_CHUNK - 1).min(tip);
        let report = match wallet.sync(&Capped {
            inner: &source,
            cap,
        }) {
            Ok(r) => r,
            Err(e) => {
                let changed = wallet.state().scan != before;
                self.note_error(format!("scan: {e}"));
                if changed {
                    let _ = self.save();
                }
                return false;
            }
        };
        if report.rewound_to.is_some() {
            tracing::info!(
                "reorganisation: the wallet went back to height {}",
                report.rewound_to.unwrap_or(0)
            );
            // The wallet's own transactions of the abandoned blocks are
            // unconfirmed again: hand them to the node once more.
            wallet.rebroadcast(&*source);
        }
        let mut changed = wallet.state().scan != before;
        let behind = wallet.next_height() <= tip;
        match self.ledger.absorb(wallet, &source) {
            Ok(c) => {
                changed |= c;
                self.last_error = None;
            }
            Err(e) => self.note_error(format!("ledger: {e}")),
        }
        if behind && self.scan_started.is_none() {
            self.scan_started = Some(Instant::now());
        }
        if !behind {
            self.scan_started = None;
        }
        self.scanning = behind;
        if changed && let Err(e) = self.save() {
            self.note_error(format!("save: {}", e.message));
        }
        behind
    }

    /// Fails unless the wallet has scanned up to the verified tip.
    pub fn require_synced(&self) -> Rr<()> {
        let w = self.wallet_ref()?;
        let tip = self
            .source
            .verified_tip()
            .map_err(|e| RpcError::new(RPC_MISC_ERROR, e.to_string()))?;
        match w.state().scan.recent.last() {
            Some(r) if r.height == tip.height && r.hash == tip.hash => Ok(()),
            _ => Err(RpcError::new(
                RPC_CLIENT_IN_INITIAL_DOWNLOAD,
                "the wallet is still scanning the chain; try again when getwalletinfo shows scanning: false",
            )),
        }
    }

    /// The fee rate of the next transaction, qubit per 1000 bytes:
    /// `settxfee` if it was set, else the node's estimate for about six
    /// blocks, never below the relay minimum.
    pub fn fee_rate(&self) -> Rr<u64> {
        let estimate = self
            .source
            .fee_estimate()
            .map_err(|e| RpcError::new(RPC_MISC_ERROR, format!("fee estimate: {e}")))?;
        let floor = estimate.min_relay.max(1);
        if self.tx_fee > 0 {
            return Ok(self.tx_fee.max(floor));
        }
        Ok(estimate.six.max(floor))
    }

    /// Outpoints that unconfirmed transactions of the wallet spend.
    pub fn spent_by_pending(&self) -> HashSet<OutPoint> {
        self.wallet.as_ref().map_or_else(HashSet::new, |w| {
            w.pending()
                .iter()
                .filter(|p| p.status == PendingStatus::Broadcast)
                .flat_map(|p| p.tx.inputs.iter().copied())
                .collect()
        })
    }

    /// Whether a name output is doing its job (a live record, an unused
    /// pre-commitment) and so is not a coin.
    fn on_name_duty(w: &Wallet, o: &OwnedOutput) -> bool {
        let next = w.next_height();
        match &o.output {
            TxOut::Name { .. } => match &o.name {
                Some(meta) => next <= meta.expiry.saturating_add(w.params().qid_grace),
                None => true,
            },
            TxOut::NameCommit { .. } => {
                next.saturating_sub(o.height) <= w.params().qid_commit_max
                    && w.state()
                        .name_commits
                        .iter()
                        .any(|c| c.outpoint == o.outpoint)
            }
            _ => false,
        }
    }

    pub fn is_mature(w: &Wallet, o: &OwnedOutput) -> bool {
        !o.reward || w.next_height() >= o.height.saturating_add(w.params().reward_maturity)
    }

    /// The wallet's coins: confirmed, mature, under one of its keys, not
    /// spent by one of its own unconfirmed transactions, not a name record.
    pub fn coins(&self) -> Vec<&OwnedOutput> {
        let Some(w) = &self.wallet else {
            return Vec::new();
        };
        let spent = self.spent_by_pending();
        w.state()
            .outputs
            .values()
            .filter(|o| {
                o.spent.is_none()
                    && matches!(o.owner, Owner::Key(_))
                    && !spent.contains(&o.outpoint)
                    && Self::is_mature(w, o)
                    && !Self::on_name_duty(w, o)
            })
            .collect()
    }

    /// Confirmations of a block at `height`, counted from the last block
    /// the wallet scanned.
    pub fn confirmations(&self, height: u64) -> i64 {
        match self.wallet_tip() {
            Some(tip) if tip >= height => (tip - height + 1) as i64,
            _ => 0,
        }
    }

    /// The change and self-payments of the wallet's unconfirmed
    /// transactions: `(txid, vout, address commitment, value)`.
    ///
    /// Only a transaction whose every input is a coin of this wallet
    /// counts, as in Bitcoin Core: an unconfirmed payment funded by
    /// somebody else (a cold-storage refill broadcast through
    /// `finalizepsqt`, for one) can still be replaced by its senders and is
    /// not part of the balance before a block holds it.
    pub fn pending_own_outputs(&self) -> Vec<(Hash32, u32, Hash32, u64)> {
        let Some(w) = &self.wallet else {
            return Vec::new();
        };
        let outputs = &w.state().outputs;
        let mut out = Vec::new();
        for p in w.pending() {
            if p.status != PendingStatus::Broadcast {
                continue;
            }
            let own_funds = p.tx.inputs.iter().all(|i| {
                outputs
                    .get(i)
                    .is_some_and(|o| matches!(o.owner, Owner::Key(_)))
            });
            if !own_funds {
                continue;
            }
            for (i, o) in p.tx.outputs.iter().enumerate() {
                if let TxOut::Pay { value, commitment } = o
                    && w.is_own_key_address(commitment)
                {
                    out.push((p.txid, i as u32, *commitment, *value));
                }
            }
        }
        out
    }

    /// `(trusted, immature, names)` in qubit. Trusted is every coin plus
    /// the change of the wallet's own unconfirmed transactions.
    pub fn balances(&self) -> (u64, u64, u64) {
        let Some(w) = &self.wallet else {
            return (0, 0, 0);
        };
        let coins: u64 = self.coins().iter().map(|o| o.output.value()).sum();
        let change: u64 = self.pending_own_outputs().iter().map(|o| o.3).sum();
        let mut immature = 0u64;
        let mut names = 0u64;
        for o in w.state().outputs.values() {
            if o.spent.is_some() || !matches!(o.owner, Owner::Key(_)) {
                continue;
            }
            if Self::on_name_duty(w, o) {
                names = names.saturating_add(o.output.value());
            } else if !Self::is_mature(w, o) {
                immature = immature.saturating_add(o.output.value());
            }
        }
        (coins.saturating_add(change), immature, names)
    }

    /// Reserves the coins of a planned transaction while it is signed.
    pub fn reserve(&mut self, psqt: &Psqt) -> Rr<()> {
        self.wallet_mut()?.store_psqt(psqt, SEND_RESERVATION);
        Ok(())
    }

    /// Gives the coins of a planned transaction back.
    pub fn release(&mut self, unsigned_txid: &Hash32) {
        if let Some(w) = self.wallet.as_mut() {
            w.drop_psqt(unsigned_txid);
        }
        let _ = self.save();
    }

    /// The last step of a send: validates the signed transaction with the
    /// consensus code, hands it to the node and records it. Either the
    /// transaction is with the node and its id is returned, or nothing was
    /// sent, its coins are free again and an error is returned.
    pub fn finish(
        &mut self,
        mut psqt: Psqt,
        planned: Option<(u64, usize)>,
        ceiling: Option<u64>,
        comment: Option<String>,
        to: Option<String>,
    ) -> Rr<Hash32> {
        let unsigned = psqt.txid();
        let source = self.source.clone();
        let result = (|| -> Rr<Hash32> {
            let w = self.wallet.as_mut().ok_or_else(no_keys)?;
            let verified = w.finalize_psqt(&mut psqt, &*source, ceiling)?;
            if let Some((fee, size)) = planned
                && (verified.fee() != fee || verified.size() != size)
            {
                return Err(RpcError::wallet(
                    "the signed transaction differs from the plan; nothing was sent",
                ));
            }
            let txid = verified.txid();
            match source.submit_tx(verified.tx()) {
                Ok(id) if id == txid => {}
                Ok(_) => {
                    return Err(RpcError::wallet(
                        "the node answered with another transaction id; nothing is recorded as sent",
                    ));
                }
                Err(SourceError::Rejected(m)) => {
                    return Err(RpcError::new(crate::error::RPC_VERIFY_REJECTED, m));
                }
                Err(SourceError::Unavailable(m)) => {
                    // The answer was lost. If a node has the transaction it
                    // was sent; if none has it, it was not.
                    let known = (0..3).any(|i| {
                        if i > 0 {
                            std::thread::sleep(Duration::from_millis(500));
                        }
                        matches!(source.tx_info(&txid), Ok(Some(_)))
                    });
                    if !known {
                        return Err(RpcError::new(
                            RPC_MISC_ERROR,
                            format!("the transaction was not sent: {m}"),
                        ));
                    }
                }
            }
            w.broadcast(verified, &AlreadySent)?;
            Ok(txid)
        })();
        match &result {
            Ok(txid) => self.ledger.note_sent(txid, comment, to),
            Err(_) => {
                if let Some(w) = self.wallet.as_mut() {
                    w.drop_psqt(&unsigned);
                }
            }
        }
        if let Err(e) = self.save() {
            // The transaction is with the node; the wallet will see it in a
            // block even if this state could not be written.
            self.note_error(format!("save: {}", e.message));
        }
        result
    }
}

fn no_keys() -> RpcError {
    RpcError::new(
        crate::error::RPC_WALLET_KEYPOOL_RAN_OUT,
        "Error: Keypool ran out, please call walletpassphrase first (the daemon has no key list yet)",
    )
}

/// A job for a thread that owns a `T`.
pub type Job<T> = Box<dyn FnOnce(&mut T) + Send>;

/// The way to a thread that owns a `T`: closures in, answers out.
pub struct Handle<T> {
    jobs: std::sync::Mutex<Option<mpsc::Sender<Job<T>>>>,
}

impl<T: 'static> Handle<T> {
    pub fn new() -> (Self, mpsc::Receiver<Job<T>>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                jobs: std::sync::Mutex::new(Some(tx)),
            },
            rx,
        )
    }

    /// Runs `f` on the owning thread and waits for its answer.
    pub async fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut T) -> R + Send + 'static,
    ) -> Rr<R> {
        let gone = || RpcError::internal("the daemon is shutting down");
        let (answer, wait) = tokio::sync::oneshot::channel::<R>();
        let job: Job<T> = Box::new(move |t| {
            let _ = answer.send(f(t));
        });
        {
            let guard = self.jobs.lock().map_err(|_| gone())?;
            guard
                .as_ref()
                .ok_or_else(gone)?
                .send(job)
                .map_err(|_| gone())?;
        }
        wait.await.map_err(|_| gone())
    }

    /// Closes the channel: the owning thread ends its loop.
    pub fn close(&self) {
        if let Ok(mut guard) = self.jobs.lock() {
            *guard = None;
        }
    }
}

/// The engine's loop: answers closures, and between them looks at the node
/// whenever the poll interval has passed (at once while a scan is behind).
pub fn run(mut core: Core, jobs: mpsc::Receiver<Job<Core>>) {
    let poll = core.cfg.poll;
    let mut next_tick = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next_tick {
            let more = core.tick();
            next_tick = Instant::now() + if more { Duration::from_millis(1) } else { poll };
        }
        let wait = next_tick.saturating_duration_since(Instant::now());
        match jobs.recv_timeout(wait) {
            Ok(job) => job(&mut core),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if let Err(e) = core.save() {
        tracing::warn!("the state could not be saved at shutdown: {}", e.message);
    }
}

/// The mode as text for `getwalletinfo`.
pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::LocalFullNode => "local_full_node",
        Mode::RemoteLight => "remote_light",
    }
}
