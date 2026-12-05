//! The only place in the daemon that ever holds keys.
//!
//! While the wallet is locked, which it is from the start, the daemon holds
//! no key material at all: the encrypted wallet file is on disk and its
//! password is not known to the process. `walletpassphrase` opens the file
//! on this thread; the opened wallet lives here until the timeout passes or
//! `walletlock` is called, and is then dropped (its secrets are wiped when
//! dropped). Signatures are made here and nowhere else.
//!
//! The signing wallet is never synchronised. It signs what the watch-only
//! wallet planned; before a transaction leaves the daemon the watch-only
//! wallet runs the full consensus check on it.

use crate::engine::{KeyList, KeyNeeds};
use crate::error::{RPC_WALLET_PASSPHRASE_INCORRECT, RpcError, Rr};
use qubiqoin_client::NodeSource;
use qubiqoin_core::Network;
use qubiqoin_wallet_core::keys::{KeyPath, Purpose};
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet};
use qubiqoin_wallet_core::{ChainSource, Psqt, WalletError};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The longest unlock, as in Bitcoin Core (about three years).
pub const MAX_UNLOCK_SECS: u64 = 100_000_000;

pub struct Signer {
    path: PathBuf,
    network: Network,
    source: Arc<NodeSource>,
    wallet: Option<Wallet>,
    until: Option<Instant>,
    /// Unix time until which the wallet is unlocked; 0 while it is locked.
    /// For `getwalletinfo`.
    unlocked_until: Arc<AtomicU64>,
}

/// What an unlock gives the engine: the key list for the watch-only wallet
/// and the facts it needs to create one.
pub struct Unlocked {
    pub export: Option<KeyList>,
    pub birthday: u64,
    pub gap_limit: u32,
}

impl Signer {
    pub fn new(
        path: PathBuf,
        network: Network,
        source: Arc<NodeSource>,
        unlocked_until: Arc<AtomicU64>,
    ) -> Self {
        Self {
            path,
            network,
            source,
            wallet: None,
            until: None,
            unlocked_until,
        }
    }

    pub fn is_unlocked(&self) -> bool {
        self.wallet.is_some()
    }

    pub fn lock(&mut self) {
        // Dropping the wallet wipes its secrets.
        self.wallet = None;
        self.until = None;
        self.unlocked_until.store(0, Ordering::SeqCst);
    }

    /// Locks the wallet if its time is up.
    pub fn expire(&mut self) {
        if self.until.is_some_and(|t| Instant::now() >= t) {
            self.lock();
            tracing::info!("the wallet locked itself: the unlock time is over");
        }
    }

    /// Opens the wallet file with `passphrase` for `seconds`. With
    /// `needs.refill` (or always on the first unlock) the key list for the
    /// watch-only wallet is made here too: keys that are not in the wallet
    /// file's cache yet take about 150 ms each, in parallel.
    pub fn unlock(
        &mut self,
        passphrase: Zeroizing<String>,
        seconds: u64,
        needs: KeyNeeds,
        expected_wallet: Option<[u8; 32]>,
    ) -> Rr<Unlocked> {
        let wallet = match Wallet::open(&self.path, &passphrase, None) {
            Ok(w) => w,
            Err(WalletError::Unlock) => {
                return Err(RpcError::new(
                    RPC_WALLET_PASSPHRASE_INCORRECT,
                    "Error: The wallet passphrase entered was incorrect.",
                ));
            }
            Err(WalletError::WrongPassphrase) => {
                return Err(RpcError::wallet(
                    "this wallet was made with an additional recovery passphrase; the daemon does not support such wallets",
                ));
            }
            Err(e) => {
                return Err(RpcError::wallet(format!(
                    "cannot open the wallet file: {e}"
                )));
            }
        };
        drop(passphrase);
        if wallet.is_watch_only() {
            return Err(RpcError::wallet(
                "the wallet file is watch-only: it holds no keys to sign with",
            ));
        }
        if wallet.network() != self.network {
            return Err(RpcError::wallet(
                "the wallet file is for another network than the daemon",
            ));
        }
        if expected_wallet.is_some_and(|id| id != wallet.wallet_id()) {
            return Err(RpcError::wallet(
                "the state in the data directory belongs to another wallet file",
            ));
        }
        self.wallet = Some(wallet);
        let seconds = seconds.min(MAX_UNLOCK_SECS);
        self.until = Some(Instant::now() + Duration::from_secs(seconds));
        self.unlocked_until.store(
            qubiqoin_core::now().saturating_add(seconds),
            Ordering::SeqCst,
        );
        let export = if needs.refill {
            Some(self.export(needs)?)
        } else {
            None
        };
        let w = self.wallet.as_ref().ok_or_else(RpcError::locked)?;
        Ok(Unlocked {
            export,
            birthday: w.state().birthday,
            gap_limit: w.settings().gap_limit,
        })
    }

    /// The key list of the first `needs` keys of each chain. Keys that were
    /// derived for it are written to the wallet file's cache.
    ///
    /// The marks of handed-out addresses go both ways here: the addresses
    /// the daemon handed out (`needs.receive_issued`) are recorded in the
    /// wallet file, and the keys the wallet file records as handed out are
    /// returned for the daemon, so that neither hands out an address the
    /// other already gave to someone.
    pub fn export(&mut self, needs: KeyNeeds) -> Rr<KeyList> {
        let w = self.wallet.as_mut().ok_or_else(RpcError::locked)?;
        let before = w.state().keys.len();
        let account = w.state().account;
        if let Some(last) = needs.name.checked_sub(1) {
            w.key(KeyPath::new(account, Purpose::Name, last))?;
        }
        // The mining key the watch-only wallet hands out as its mining
        // address.
        w.mining_address()?;
        // Never fewer keys than the wallet file's cache holds: a daemon
        // that starts again from a backup of the wallet file gets every
        // address it handed out before the backup was made.
        let cached = |p: Purpose| {
            w.state()
                .keys
                .iter()
                .filter(|k| k.path.purpose == p)
                .count() as u32
        };
        let receive = needs.receive.max(cached(Purpose::Receive));
        let change = needs.change.max(cached(Purpose::Change));
        let export = w.export_watch_only(receive, change)?;
        let handed_out: Vec<KeyPath> = (0..needs.receive_issued)
            .map(|i| KeyPath::new(account, Purpose::Receive, i))
            .collect();
        let marked = w.note_issued(&handed_out);
        if w.state().keys.len() != before || marked > 0 {
            w.save()?;
        }
        let issued: Vec<KeyPath> = w
            .state()
            .keys
            .iter()
            .filter(|k| k.issued || k.used)
            .map(|k| k.path)
            .collect();
        Ok(KeyList { export, issued })
    }

    /// Signs every input of `psqt` the wallet holds a needed key for (about
    /// two seconds per signature, in parallel). With `check_chain` the
    /// outputs the PSQT says it spends are compared with the chain first.
    pub fn sign(&mut self, mut psqt: Psqt, check_chain: bool) -> Rr<(Psqt, usize)> {
        self.expire();
        let w = self.wallet.as_ref().ok_or_else(RpcError::locked)?;
        let source: &dyn ChainSource = &*self.source;
        let report = w.sign_psqt(
            &mut psqt,
            &SignOptions {
                source: check_chain.then_some(source),
                ..SignOptions::default()
            },
        )?;
        Ok((psqt, report.signed))
    }
}

/// The signer's loop: answers closures and locks the wallet when its time
/// is up.
pub fn run(mut signer: Signer, jobs: std::sync::mpsc::Receiver<crate::engine::Job<Signer>>) {
    loop {
        match jobs.recv_timeout(Duration::from_millis(200)) {
            Ok(job) => job(&mut signer),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        signer.expire();
    }
    signer.lock();
}
