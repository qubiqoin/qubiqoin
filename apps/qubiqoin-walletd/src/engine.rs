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
//! | `ledger.json` | one line per received and sent output, abandoned blocks, `name_register` jobs, request ids and their outcome, whether a node has each unconfirmed transaction, the inputs of signed transactions that were released (refused or abandoned) |
//! | `ledger-archive/` | the lines of `ledger.json` that are buried at least [`crate::ledger::ARCHIVE_DEPTH`] blocks deep, in parts that are written once ([`crate::ledger::Ledger::save`]) |
//! | `headers.dat` | the verified header chain |
//! | `.cookie` | the authentication cookie, while the daemon runs |
//! | `.lock` | held while a daemon runs on this directory |
//!
//! # A transaction is recorded before any node sees it
//!
//! [`Core::commit`] validates a signed transaction, records it as pending
//! (its coins are then not used for anything else) and writes the state to
//! disk. Only then is it handed to a node, and [`Core::settle`] takes the
//! answer:
//!
//! * a node took it, or says it has it: recorded as accepted;
//! * every node asked refused it by a rule: none holds it, the record is
//!   taken back and the coins are free;
//! * anything else (no answer, a broken connection, an error status): the
//!   outcome is **unknown**. A node may hold the transaction. It stays
//!   recorded with its coins reserved, and [`Core::resubmit`] asks the
//!   nodes by its id and hands it to them again until one has it.
//!
//! Nothing but an explicit refusal by every node, or `abandontransaction`
//! after every node said it does not know the transaction, releases coins.
//! Even then the next payments spend one coin of every released
//! transaction ([`Core::released_coins`]): a node that said it refused one
//! may hold it anyway.
//!
//! # Keys the wallet watches
//!
//! The watch-only wallet looks for payments to an explicit list of keys;
//! it cannot derive any. The list reaches `keypool` keys beyond the highest
//! address that was handed out and `lookahead` keys beyond the highest that
//! was ever paid, and is extended by the signer whenever the wallet is
//! unlocked. A wallet that scans the chain for the first time (a new data
//! directory: a restore) may be given keys after it has scanned blocks that
//! paid them; it then scans again from its birthday, until a whole scan
//! ends with a full look-ahead of unpaid keys at the end.

use crate::config::Config;
use crate::error::{
    RPC_CLIENT_IN_INITIAL_DOWNLOAD, RPC_MISC_ERROR, RPC_WALLET_ERROR, RpcError, Rr,
};
use crate::ledger::{Broadcast, Ledger};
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
use qubiqoin_wallet_core::wallet::{Committed, Wallet, WalletOptions, WatchOnlyExport};
use qubiqoin_wallet_core::{ChainSource, ChainTip, FeeEstimate, NameInfo, Psqt};
use rand_core::RngCore;
use std::collections::{HashMap, HashSet};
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
/// Change keys watched beyond the highest change key that was paid. The
/// wallet uses its change keys in order, so a gap arises only from
/// transactions that were never confirmed.
pub const CHANGE_LOOKAHEAD: u32 = 20;
/// How often the nodes are asked whether they still have the wallet's
/// unconfirmed transactions (also asked after every new block and at
/// start). A node keeps its pool in memory only.
pub const RESUBMIT_EVERY: Duration = Duration::from_secs(5);

/// How many keys of each chain the watch-only wallet should hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyNeeds {
    pub receive: u32,
    pub change: u32,
    pub name: u32,
    /// Whether half of the pool of some chain is used up, the look-ahead
    /// beyond the highest paid address is no longer whole, or there is no
    /// wallet yet: time to ask the signing wallet for more keys.
    pub refill: bool,
    /// Receiving addresses below this index were handed out or paid: the
    /// signing wallet records it in the wallet file, so that a backup of
    /// the file (and any other program that opens it) knows.
    pub receive_issued: u32,
}

/// What the signing wallet gives the watch-only wallet.
#[derive(Clone, Debug)]
pub struct KeyList {
    pub export: WatchOnlyExport,
    /// The keys the wallet file records as handed out or paid (for example
    /// the address `qubiqoin-wallet-cli new` showed): the daemon does not
    /// hand them out again.
    pub issued: Vec<qubiqoin_wallet_core::keys::KeyPath>,
}

/// How the receiving addresses were used: what an operator watches to know
/// whether a restore from the recovery phrase would find everything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressUse {
    /// Addresses handed out or paid.
    pub handed_out: u32,
    /// The highest address that was paid, plus one.
    pub paid_up_to: u32,
    /// The longest run of handed-out addresses in a row that were never
    /// paid. A restore from the phrase finds everything only with a
    /// look-ahead above this.
    pub longest_unpaid_run: u32,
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
    /// Transactions that were recorded and whose first submission is under
    /// way: what [`Core::settle`] needs to take a refused one back.
    submitting: HashMap<Hash32, Committed>,
    /// When the nodes are next asked about the unconfirmed transactions.
    resubmit_at: Instant,
    /// The verified tip at the last look, to notice a new block.
    last_tip: Option<Hash32>,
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
            submitting: HashMap::new(),
            resubmit_at: Instant::now(),
            last_tip: None,
        };
        core.configure_wallet();
        // A send that was being signed when the daemon stopped left its
        // coins reserved; nothing is signing now.
        core.release_reservations();
        core.recover_requests();
        if let Some(point) = &core.cfg.test_pause {
            tracing::warn!(
                "test pause point {point:?} is armed (QUBIQOIN_WALLETD_TEST_PAUSE, development network only)"
            );
        }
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

    /// Writes the watch-only wallet, then the ledger, each atomically and
    /// flushed to disk.
    pub fn save(&mut self) -> Rr<()> {
        self.save_parts(None)
    }

    /// As [`Core::save`], with the test pause point `point` between the two
    /// files.
    fn save_pausing_between(&mut self, point: &str) -> Rr<()> {
        self.save_parts(Some(point))
    }

    fn save_parts(&mut self, between: Option<&str>) -> Rr<()> {
        if let Some(w) = &self.wallet {
            w.save()?;
            if let Some(point) = between {
                pause_point(&self.cfg, point);
            }
            let path = self.path(LEDGER_FILE);
            self.ledger
                .save(&path)
                .map_err(|e| RpcError::new(RPC_WALLET_ERROR, e))?;
        }
        Ok(())
    }

    /// Decides the requests that were in progress when the daemon stopped
    /// (see [`Ledger::recover_requests`]).
    fn recover_requests(&mut self) {
        let Some(w) = self.wallet.as_ref() else {
            return;
        };
        let tip = w.height().unwrap_or(0);
        let entries: HashSet<Hash32> = self.ledger.entries.iter().map(|e| e.txid).collect();
        let recorded = |txid: &Hash32| -> Option<Vec<String>> {
            let inputs = |tx: &Transaction| {
                tx.inputs
                    .iter()
                    .map(|i| format!("{}:{}", hex::encode(i.txid), i.index))
                    .collect::<Vec<_>>()
            };
            if let Some(p) = w.pending().iter().find(|p| p.txid == *txid) {
                return Some(inputs(&p.tx));
            }
            (entries.contains(txid) || w.state().history.iter().any(|h| h.txid == *txid))
                .then(Vec::new)
        };
        let decided = self.ledger.recover_requests(recorded, tip);
        if decided.is_empty() {
            return;
        }
        for (id, outcome) in &decided {
            match outcome {
                crate::ledger::Recovered::Sent(txid) => {
                    // The ledger was not written after the transaction was
                    // recorded: what is known about its broadcast is
                    // nothing.
                    if let Some(t) = hex::decode(txid)
                        .ok()
                        .and_then(|v| Hash32::try_from(v).ok())
                    {
                        self.ledger.note_sent(&t, None, None);
                        if self.ledger.broadcast_of(&t).is_none() {
                            self.ledger.set_broadcast(
                                &t,
                                Broadcast::Unknown("recorded before the daemon stopped".into()),
                            );
                        }
                    }
                    tracing::info!(
                        "request {id:?} was in progress when the daemon stopped; its transaction {txid} is recorded: sent"
                    );
                }
                crate::ledger::Recovered::Failed => tracing::warn!(
                    "request {id:?} was in progress when the daemon stopped before its transaction was recorded: failed, nothing was sent"
                ),
                crate::ledger::Recovered::Earlier => tracing::info!(
                    "request {id:?}: a replacement was being made when the daemon stopped; its earlier transaction stands"
                ),
            }
        }
        if let Err(e) = self.save() {
            // Decided again from the same files at the next start.
            self.note_error(format!("save: {}", e.message));
        }
    }

    /// Ends a payment that was planned and not recorded: its coins are
    /// free again, and its request (if any) is failed, or back to its
    /// earlier transaction. If that cannot be written, the request stays in
    /// progress until the next start decides it from what is on disk: the
    /// answer to a retry never runs ahead of the files.
    pub fn abort_send(&mut self, unsigned_txid: &Hash32, request: Option<&str>, e: &RpcError) {
        if let Some(w) = self.wallet.as_mut() {
            w.drop_psqt(unsigned_txid);
        }
        let before = request.and_then(|id| self.ledger.requests.get(id).cloned());
        if let Some(id) = request {
            let tip = self.wallet_tip().unwrap_or(0);
            self.ledger.request_failed(id, e.code, &e.message, tip);
        }
        if let Err(se) = self.save() {
            if let (Some(id), Some(b)) = (request, before) {
                self.ledger.requests.insert(id.to_string(), b);
            }
            self.note_error(format!("save: {}", se.message));
        }
    }

    /// How many keys the watch-only wallet should hold on each chain: the
    /// configured pool beyond the highest key that was handed out or paid.
    pub fn key_needs(&self) -> KeyNeeds {
        self.key_needs_for(self.cfg.keypool)
    }

    /// As [`Core::key_needs`], for a pool of `pool` unused keys.
    ///
    /// A chain holds `pool` keys beyond the highest key that was handed out
    /// or paid, and its look-ahead beyond the highest key that was paid
    /// (`lookahead` for receiving addresses, [`CHANGE_LOOKAHEAD`] for
    /// change). More keys are wanted when half of the pool is used up or
    /// the look-ahead is no longer whole; the list is then extended a tenth
    /// of the look-ahead further, so that not every payment asks for a key.
    pub fn key_needs_for(&self, pool: u32) -> KeyNeeds {
        let lookahead = self.cfg.lookahead;
        let change_lookahead = lookahead.min(CHANGE_LOOKAHEAD);
        let Some(w) = &self.wallet else {
            return KeyNeeds {
                receive: pool.max(lookahead.saturating_add(lookahead / 10)),
                change: pool.max(change_lookahead),
                name: NAME_KEYPOOL,
                refill: true,
                receive_issued: 0,
            };
        };
        let keys = &w.state().keys;
        let receive_issued = keys
            .iter()
            .filter(|k| k.path.purpose == Purpose::Receive && (k.used || k.issued))
            .map(|k| k.path.index.saturating_add(1))
            .max()
            .unwrap_or(0);
        let want = |purpose: Purpose, pool: u32, lookahead: u32| -> (u32, bool) {
            let (mut top, mut paid, mut have) = (0u32, 0u32, 0u32);
            for k in keys.iter().filter(|k| k.path.purpose == purpose) {
                have += 1;
                if k.used {
                    paid = paid.max(k.path.index.saturating_add(1));
                }
                if k.used || k.issued {
                    top = top.max(k.path.index.saturating_add(1));
                }
            }
            let low = top
                .saturating_add((pool / 2).max(1))
                .max(paid.saturating_add(lookahead));
            let want = top.saturating_add(pool).max(
                paid.saturating_add(lookahead)
                    .saturating_add(lookahead / 10),
            );
            (want.max(have), have < low)
        };
        let (receive, a) = want(Purpose::Receive, pool, lookahead);
        let (change, b) = want(Purpose::Change, pool, change_lookahead);
        let (name, c) = want(Purpose::Name, NAME_KEYPOOL, 0);
        KeyNeeds {
            receive,
            change,
            name,
            refill: a || b || c,
            receive_issued,
        }
    }

    /// Whether the list of keys reaches a whole look-ahead beyond the
    /// highest paid key of the receive and change chains: the condition
    /// under which a scan from the birthday has found everything.
    pub fn lookahead_is_whole(&self) -> bool {
        let Some(w) = &self.wallet else {
            return false;
        };
        let whole = |purpose: Purpose, lookahead: u32| {
            let (mut paid, mut have) = (0u32, 0u32);
            for k in w.state().keys.iter().filter(|k| k.path.purpose == purpose) {
                have += 1;
                if k.used {
                    paid = paid.max(k.path.index.saturating_add(1));
                }
            }
            have >= paid.saturating_add(lookahead)
        };
        whole(Purpose::Receive, self.cfg.lookahead)
            && whole(Purpose::Change, self.cfg.lookahead.min(CHANGE_LOOKAHEAD))
    }

    /// How the receiving addresses were used.
    pub fn address_use(&self) -> AddressUse {
        let mut out = AddressUse::default();
        let Some(w) = &self.wallet else {
            return out;
        };
        // The keys are ascending by path.
        let mut run = 0u32;
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for k in w
            .state()
            .keys
            .iter()
            .filter(|k| k.path.purpose == Purpose::Receive)
        {
            let end = k.path.index.saturating_add(1);
            if k.used {
                out.paid_up_to = end;
                run = 0;
            } else {
                run += 1;
            }
            if k.used || k.issued {
                out.handed_out = end;
                runs.push((end, run));
            }
        }
        out.longest_unpaid_run = runs.iter().map(|(_, r)| *r).max().unwrap_or(0);
        out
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
    pub fn apply_keys(&mut self, list: &KeyList, birthday: u64, gap_limit: u32) -> Rr<usize> {
        let export = &list.export;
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
                let scanned = w.next_height() > w.state().birthday;
                let added = w.extend_watch_only(export)?;
                // During a restore scan a new key may have been paid in a
                // block that was scanned without it.
                if added > 0 && scanned && self.ledger.restore_scan && !self.ledger.late_keys {
                    self.ledger.late_keys = true;
                    tracing::info!(
                        "{added} keys were added while the chain is scanned for the first time; the scan will be repeated from the wallet's birthday"
                    );
                }
                added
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
                // A wallet this data directory has never scanned: addresses
                // may have been handed out, and paid, before.
                self.ledger.restore_scan = true;
                let n = w.state().keys.len();
                self.wallet = Some(w);
                self.configure_wallet();
                self.scanning = true;
                n
            }
        };
        if let Some(w) = self.wallet.as_mut() {
            w.note_issued(&list.issued);
        }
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
                // When the node is back its pool may be empty.
                self.resubmit_at = Instant::now();
                return false;
            }
        };
        let tip = status.tip.height;
        if status.usable == 0 {
            self.note_error("every node was dropped: no chain data can be fetched");
        }
        if self.last_tip != Some(status.tip.hash) {
            self.last_tip = Some(status.tip.hash);
            self.resubmit_at = Instant::now();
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
            // unconfirmed again: the nodes are asked about them at once.
            self.resubmit_at = Instant::now();
        }
        let mut changed = wallet.state().scan != before;
        let mut behind = wallet.next_height() <= tip;
        match self.ledger.absorb(wallet, &source) {
            Ok(c) => {
                changed |= c;
                self.last_error = None;
            }
            Err(e) => self.note_error(format!("ledger: {e}")),
        }
        if !behind {
            changed |= self.ledger.forget_old_requests(tip);
            if self.ledger.restore_scan {
                if self.ledger.late_keys {
                    self.scan_again(None);
                    behind = true;
                    changed = true;
                } else if self.lookahead_is_whole() {
                    self.ledger.restore_scan = false;
                    changed = true;
                    tracing::info!(
                        "the first scan of the chain is complete: every key up to a full look-ahead beyond the last paid address was looked for"
                    );
                }
            }
        }
        if behind && self.scan_started.is_none() {
            self.scan_started = Some(Instant::now());
        }
        if !behind {
            self.scan_started = None;
            if Instant::now() >= self.resubmit_at {
                changed |= self.resubmit();
                self.resubmit_at = Instant::now() + RESUBMIT_EVERY;
            }
        }
        self.scanning = behind;
        if changed && let Err(e) = self.save() {
            self.note_error(format!("save: {}", e.message));
        }
        behind
    }

    /// Makes the wallet scan the chain again from `from` (its birthday
    /// when `None`), as a restore does: until a whole scan ends with a full
    /// look-ahead of unpaid keys. Nothing is reported as removed because
    /// of it; the lists are incomplete until the scan is done.
    pub fn scan_again(&mut self, from: Option<u64>) {
        let Some(w) = self.wallet.as_mut() else {
            return;
        };
        let from = from.unwrap_or(w.state().birthday);
        tracing::info!("scanning the chain again from height {from}");
        w.rescan_from(from);
        self.ledger.reset_for_rescan();
        self.ledger.restore_scan = true;
        self.ledger.late_keys = false;
        self.scanning = true;
        self.scan_started = Some(Instant::now());
    }

    /// Asks the nodes about every unconfirmed transaction of the wallet
    /// and hands it to them again if none has it: a node keeps its pool in
    /// memory only and forgets a transaction after 72 hours, and the
    /// answer to a submission can be lost. Returns whether a record
    /// changed.
    pub fn resubmit(&mut self) -> bool {
        let Some(w) = &self.wallet else {
            return false;
        };
        let pending: Vec<(Hash32, Transaction)> = w
            .pending()
            .iter()
            .filter(|p| p.status == PendingStatus::Broadcast)
            .filter(|p| !self.submitting.contains_key(&p.txid))
            .map(|p| (p.txid, p.tx.clone()))
            .collect();
        let mut changed = false;
        for (txid, tx) in pending {
            let id = hex::encode(txid);
            let state = match self.source.tx_seen(&txid) {
                Ok(Some(_)) => Broadcast::Accepted,
                Ok(None) => match self.source.submit_tx(&tx) {
                    Ok(_) => {
                        tracing::info!(
                            "transaction {id} was not with any node; it was handed to them again"
                        );
                        Broadcast::Accepted
                    }
                    Err(SourceError::Rejected(rule)) => {
                        if self.ledger.broadcast_of(&txid)
                            != Some(&Broadcast::Rejected(rule.clone()))
                        {
                            tracing::warn!(
                                "transaction {id} is with no node and was refused when handed to them again ({rule}); it stays recorded with its coins reserved until it is abandoned or replaced"
                            );
                        }
                        Broadcast::Rejected(rule)
                    }
                    Err(SourceError::Unavailable(why)) => Broadcast::Unknown(why),
                },
                // Nothing can be concluded: what is recorded stays, unless
                // nothing was recorded yet.
                Err(e) => match self.ledger.broadcast_of(&txid) {
                    Some(_) => continue,
                    None => Broadcast::Unknown(e.to_string()),
                },
            };
            changed |= self.ledger.set_broadcast(&txid, state);
        }
        changed
    }

    /// Unconfirmed transactions of the wallet that no node is known to
    /// have.
    pub fn unbroadcast(&self) -> usize {
        self.wallet.as_ref().map_or(0, |w| {
            w.pending()
                .iter()
                .filter(|p| p.status == PendingStatus::Broadcast)
                .filter(|p| self.ledger.broadcast_of(&p.txid) != Some(&Broadcast::Accepted))
                .count()
        })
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

    /// The fee rate of the next transaction, qubit per 1000 bytes.
    ///
    /// * After `settxfee`: that rate, whatever a node says. A node that
    ///   really wants more refuses the transaction, and the send fails with
    ///   its rule; a node cannot make the daemon pay more by claiming it.
    /// * Otherwise the nodes' estimate for about six blocks (the median of
    ///   their answers), never below the relay minimum they state and never
    ///   above `maxfeerate`: an estimate above it fails the send instead of
    ///   being paid.
    pub fn fee_rate(&self) -> Rr<u64> {
        if self.tx_fee > 0 {
            return Ok(self.tx_fee);
        }
        let estimate = self
            .source
            .fee_estimate()
            .map_err(|e| RpcError::new(RPC_MISC_ERROR, format!("fee estimate: {e}")))?;
        let rate = estimate.six.max(estimate.min_relay).max(1);
        if rate > self.cfg.max_fee_rate {
            return Err(RpcError::wallet(format!(
                "Fee rate ({}) is above maxfeerate ({}): the node's fee estimate is higher than this daemon may pay. Set a rate with settxfee or raise maxfeerate.",
                qubiqoin_client::amount::format_qbq(rate),
                qubiqoin_client::amount::format_qbq(self.cfg.max_fee_rate)
            )));
        }
        Ok(rate)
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

    /// Records the inputs of an unconfirmed transaction of the wallet that
    /// is being released (refused by every node asked, or abandoned).
    fn note_released(&mut self, txid: &Hash32) {
        let Some(p) = self
            .wallet
            .as_ref()
            .and_then(|w| w.pending().iter().find(|p| p.txid == *txid))
        else {
            return;
        };
        let inputs =
            p.tx.inputs
                .iter()
                .map(|i| format!("{}:{}", hex::encode(i.txid), i.index))
                .collect();
        self.ledger.released.insert(hex::encode(txid), inputs);
    }

    /// One coin of every released transaction that could still be
    /// confirmed, for the next payment to spend: whatever a node did with
    /// a transaction it said it refused, the two can never both be
    /// confirmed. Forgets released transactions that can no longer be.
    pub fn released_coins(&mut self) -> Vec<OutPoint> {
        let Some(w) = self.wallet.as_ref() else {
            return Vec::new();
        };
        let spendable: HashSet<OutPoint> = w.spendable_coins().iter().map(|o| o.outpoint).collect();
        let mut out = Vec::new();
        self.ledger.released.retain(|_, inputs| {
            let coins: Vec<OutPoint> = inputs
                .iter()
                .filter_map(|t| qubiqoin_client::outpoint_from_text(t).ok())
                .collect();
            // A coin of it is spent in a block (or so long ago that the
            // wallet forgot it): it can never be confirmed.
            if coins.is_empty()
                || coins
                    .iter()
                    .any(|c| w.state().outputs.get(c).is_none_or(|o| o.spent.is_some()))
            {
                return false;
            }
            // Every coin free: the next payment takes one. A coin held by
            // another unconfirmed transaction of the wallet makes that one
            // conflict with it already.
            if coins.iter().all(|c| spendable.contains(c))
                && let Some(c) = coins.first()
            {
                out.push(*c);
            }
            true
        });
        out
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
    /// not part of the balance before a block holds it. An input may also
    /// be such an output of another one (a reorganization returns a chain
    /// of the wallet's transactions to the pool). An output that another
    /// unconfirmed transaction of the wallet spends is not listed.
    pub fn pending_own_outputs(&self) -> Vec<(Hash32, u32, Hash32, u64)> {
        let Some(w) = &self.wallet else {
            return Vec::new();
        };
        let outputs = &w.state().outputs;
        let pending: Vec<_> = w
            .pending()
            .iter()
            .filter(|p| p.status == PendingStatus::Broadcast)
            .collect();
        let mut own: HashSet<Hash32> = HashSet::new();
        loop {
            let before = own.len();
            for p in &pending {
                if own.contains(&p.txid) {
                    continue;
                }
                let own_funds = p.tx.inputs.iter().all(|i| {
                    outputs
                        .get(i)
                        .is_some_and(|o| matches!(o.owner, Owner::Key(_)))
                        || (own.contains(&i.txid)
                            && pending.iter().any(|q| {
                                q.txid == i.txid
                                    && matches!(
                                        q.tx.outputs.get(i.index as usize),
                                        Some(TxOut::Pay { commitment, .. })
                                            if w.is_own_key_address(commitment)
                                    )
                            }))
                });
                if own_funds {
                    own.insert(p.txid);
                }
            }
            if own.len() == before {
                break;
            }
        }
        let spent = self.spent_by_pending();
        let mut out = Vec::new();
        for p in pending.iter().filter(|p| own.contains(&p.txid)) {
            for (i, o) in p.tx.outputs.iter().enumerate() {
                if let TxOut::Pay { value, commitment } = o
                    && w.is_own_key_address(commitment)
                    && !spent.contains(&OutPoint {
                        txid: p.txid,
                        index: i as u32,
                    })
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

    /// Validates a signed transaction with the consensus code and records
    /// it as an unconfirmed transaction of the wallet, on disk, **before**
    /// any node is asked to take it. Returns what [`Core::settle`] needs
    /// and the transaction to hand to the nodes.
    ///
    /// On an error nothing was recorded, nothing was sent and the coins the
    /// plan had reserved are free again.
    pub fn commit(
        &mut self,
        mut psqt: Psqt,
        planned: Option<(u64, usize)>,
        ceiling: Option<u64>,
        comment: Option<String>,
        to: Option<String>,
        request: Option<(String, String)>,
    ) -> Rr<(Hash32, Transaction)> {
        let unsigned = psqt.txid();
        let source = self.source.clone();
        let result = (|| -> Rr<(Committed, Transaction)> {
            let w = self.wallet.as_mut().ok_or_else(no_keys)?;
            let verified = w.finalize_psqt(&mut psqt, &*source, ceiling)?;
            if let Some((fee, size)) = planned
                && (verified.fee() != fee || verified.size() != size)
            {
                return Err(RpcError::wallet(
                    "the signed transaction differs from the plan; nothing was sent",
                ));
            }
            let tx = verified.tx().clone();
            Ok((w.commit(verified), tx))
        })();
        let (committed, tx) = match result {
            Ok(v) => v,
            Err(e) => {
                if let Some(w) = self.wallet.as_mut() {
                    w.drop_psqt(&unsigned);
                }
                let _ = self.save();
                return Err(e);
            }
        };
        let txid = committed.txid;
        self.ledger.note_sent(&txid, comment, to);
        self.ledger
            .set_broadcast(&txid, Broadcast::Unknown("not handed to a node yet".into()));
        let inputs: Vec<String> = tx
            .inputs
            .iter()
            .map(|i| format!("{}:{}", hex::encode(i.txid), i.index))
            .collect();
        let id = hex::encode(txid);
        // A replacement takes the place of the transaction it replaces in
        // the request that made it.
        let replaced: Vec<String> = self
            .wallet
            .as_ref()
            .and_then(|w| w.pending().iter().find(|p| p.txid == txid))
            .and_then(|p| p.replaces)
            .map(hex::encode)
            .into_iter()
            .collect();
        let before = self.ledger.requests.clone();
        for r in self.ledger.requests.values_mut() {
            if r.txids.last().is_some_and(|last| replaced.contains(last)) {
                r.txids.push(id.clone());
                r.inputs = inputs.clone();
                r.height = None;
            }
        }
        if let Some((request_id, digest)) = request {
            self.ledger
                .request_sent(&request_id, &digest, &txid, inputs);
        }
        if let Err(e) = self.save_pausing_between("saved-wallet-state") {
            // Not on disk: it must not leave the daemon.
            if let Some(w) = self.wallet.as_mut() {
                w.uncommit(&committed);
            }
            self.ledger.meta.remove(&id);
            self.ledger.requests = before;
            return Err(RpcError::wallet(format!(
                "the transaction could not be recorded ({}); nothing was sent",
                e.message
            )));
        }
        self.submitting.insert(txid, committed);
        Ok((txid, tx))
    }

    /// Takes the nodes' answer to the first submission of a transaction
    /// [`Core::commit`] recorded.
    ///
    /// * A node has it: `Ok`.
    /// * Every node asked refused it by a rule: the record is taken back,
    ///   the coins are free, and the refusal is the error (`-26`).
    /// * Anything else: the outcome is not known. The transaction stays
    ///   recorded with its coins reserved and is handed to the nodes again
    ///   by [`Core::resubmit`]; the call succeeds, because the payment has
    ///   been made as far as this daemon can tell and must not be made a
    ///   second time.
    pub fn settle(&mut self, txid: Hash32, outcome: Result<Hash32, SourceError>) -> Rr<Hash32> {
        let committed = self.submitting.remove(&txid);
        let id = hex::encode(txid);
        let result = match outcome {
            Ok(got) if got == txid => {
                self.ledger.set_broadcast(&txid, Broadcast::Accepted);
                Ok(txid)
            }
            Ok(_) => {
                self.ledger.set_broadcast(
                    &txid,
                    Broadcast::Unknown("a node answered with another transaction id".into()),
                );
                Ok(txid)
            }
            Err(SourceError::Rejected(rule)) => {
                self.note_released(&txid);
                if let (Some(w), Some(c)) = (self.wallet.as_mut(), committed.as_ref()) {
                    w.uncommit(c);
                }
                self.ledger.meta.remove(&id);
                Err(RpcError::new(crate::error::RPC_VERIFY_REJECTED, rule))
            }
            Err(SourceError::Unavailable(why)) => {
                tracing::warn!(
                    "transaction {id}: no node said whether it took it ({why}). It is recorded, its coins stay reserved, and it will be handed to the nodes again"
                );
                self.ledger.set_broadcast(&txid, Broadcast::Unknown(why));
                self.resubmit_at = Instant::now() + Duration::from_secs(1);
                Ok(txid)
            }
        };
        if let Err(e) = self.save() {
            self.note_error(format!("save: {}", e.message));
        }
        result
    }

    /// Forgets an unconfirmed transaction of the wallet and frees its
    /// coins, after **every** node said that it does not know it.
    pub fn abandon(&mut self, txid: &Hash32) -> Rr<()> {
        let not_eligible = |why: &str| {
            RpcError::new(
                crate::error::RPC_INVALID_ADDRESS_OR_KEY,
                format!("Transaction not eligible for abandonment: {why}"),
            )
        };
        let w = self.wallet_ref()?;
        match w.pending().iter().find(|p| p.txid == *txid) {
            Some(p) if p.status == PendingStatus::Broadcast => {}
            Some(_) => {
                return Err(not_eligible(
                    "it is confirmed, replaced or in conflict already",
                ));
            }
            None => {
                return Err(RpcError::new(
                    crate::error::RPC_INVALID_ADDRESS_OR_KEY,
                    "Invalid or non-wallet transaction id",
                ));
            }
        }
        if self.submitting.contains_key(txid) {
            return Err(not_eligible("it is being handed to the nodes right now"));
        }
        match self.source.tx_seen(txid) {
            Ok(None) => {}
            Ok(Some(info)) => {
                self.ledger.set_broadcast(txid, Broadcast::Accepted);
                return Err(not_eligible(match info.status {
                    qubiqoin_client::TxStatus::Mempool => "a node has it in its pool",
                    qubiqoin_client::TxStatus::Confirmed => "it is in a block",
                }));
            }
            Err(e) => {
                return Err(RpcError::new(
                    RPC_MISC_ERROR,
                    format!(
                        "not every node could be asked whether it has the transaction ({e}); nothing was released"
                    ),
                ));
            }
        }
        self.note_released(txid);
        if let Err(e) = self.wallet_mut().and_then(|w| Ok(w.abandon_pending(txid)?)) {
            self.ledger.released.remove(&hex::encode(txid));
            return Err(e);
        }
        if let Some(meta) = self.ledger.meta.get_mut(&hex::encode(txid)) {
            meta.broadcast = None;
        }
        tracing::info!(
            "transaction {} was abandoned: no node knows it; its coins are free",
            hex::encode(txid)
        );
        self.save()
    }
}

/// A test hook for the crash tests: when `point` is the armed pause point
/// (`QUBIQOIN_WALLETD_TEST_PAUSE`, honoured on the development network
/// only), says so on standard error and blocks the calling thread for
/// good, so that the test can kill the process at exactly this point.
pub fn pause_point(cfg: &Config, point: &str) {
    if cfg.test_pause.as_deref() != Some(point) {
        return;
    }
    eprintln!("qubiqoin-walletd: paused at test point {point}");
    loop {
        std::thread::sleep(Duration::from_secs(3600));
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
