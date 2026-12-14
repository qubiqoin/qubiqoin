//! The wallet application: its state, and the background work that keeps
//! it current (the DNA and miner supervisors, the wallet's synchronisation,
//! the automatic lock, the look for updates).

use crate::chain::{NodeSource, clean_text};
use crate::dna::{Dna, DnaConfig, DnaPhase};
use crate::miner::{Miner, MinerConfig};
use crate::oplog::Log;
use crate::proc::{Launcher, sibling};
use crate::settings::{self, DnaMode, Settings};
use crate::spend::{PendingPlan, Signing};
use crate::update::UpdateState;
use crate::vault::Vault;
use crate::view::{self, ReorgNote};
use parking_lot::Mutex;
use qubiqoin_core::Network;
use qubiqoin_wallet_core::Wallet;
use qubiqoin_wallet_core::state::HistoryKind;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How the wallet was started.
#[derive(Clone, Debug)]
pub struct Options {
    pub network: Network,
    /// The directory everything is kept under (one sub-directory per
    /// network).
    pub base_dir: PathBuf,
    /// Port of the local interface; 0 picks a free one.
    pub port: u16,
    /// Run the server and the supervisors without the native window.
    pub headless: bool,
    /// Show sample words instead of a recovery phrase, for screenshots.
    pub fixture: bool,
    /// Ports of the wallet's own DNA, when not the network's defaults.
    pub dna_api_port: Option<u16>,
    pub dna_p2p_port: Option<u16>,
}

/// An unlocked wallet.
pub struct Session {
    pub id: String,
    pub wallet: Wallet,
    /// Confirmed transactions a reorganisation took out of the chain,
    /// remembered until the wallet is locked.
    pub reorged: BTreeMap<String, ReorgNote>,
}

/// At most this many wallets are unlocked at the same time: every one keeps
/// its keys in memory and is brought up to date in every round.
pub const MAX_UNLOCKED: usize = 8;

/// An unlocked wallet that is not the active one. Nothing is sent or signed
/// with it; it is kept up to date, so its balance is current, and it locks on
/// its own timer, which counts from the moment it stopped being active.
pub struct Parked {
    pub session: Mutex<Option<Session>>,
    /// The page's copy of the wallet, as [`App::snapshot`] for the active one.
    pub snapshot: Mutex<Value>,
    pub since: Instant,
    pub sync_error: Mutex<Option<String>>,
}

/// The confirmed and pending amounts of a wallet's snapshot, in qubit.
/// "Pending" are outputs to the wallet that are not in a block yet;
/// "confirmed" is everything else its keys control (spendable, maturing
/// mining rewards, names, contracts).
pub fn balance_of(snapshot: &Value) -> Value {
    let b = &snapshot["balance"];
    let total = b["total"].as_u64().unwrap_or(0);
    let pending = b["unconfirmed"]
        .as_u64()
        .unwrap_or(0)
        .saturating_add(b["unconfirmed_untrusted"].as_u64().unwrap_or(0))
        .min(total);
    json!({
        "confirmed": total - pending,
        "pending": pending,
        "available": b["available"].as_u64().unwrap_or(0),
        "total": total,
    })
}

/// The stages of start-up, each a thing that really happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Light DNA without a node to read from, or the network is not
    /// launched: nothing is running.
    Off,
    StartingDna,
    CheckingNetwork,
    VerifyingHeaders,
    Ready,
    Failed,
}

impl Stage {
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::StartingDna => "starting",
            Self::CheckingNetwork => "checking",
            Self::VerifyingHeaders => "verifying",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

/// What the wallet knows about the node it reads from.
#[derive(Clone, Debug)]
pub struct ChainView {
    pub stage: Stage,
    pub reachable: bool,
    /// Consecutive looks that got no answer.
    pub failures: u32,
    pub error: Option<String>,
    pub info: Value,
    pub node_self: Value,
    /// Height of the chain whose headers this wallet verified itself.
    pub verified_height: Option<u64>,
    pub node_label: String,
    pub storage_bytes: Option<u64>,
    pub free_disk: Option<u64>,
}

impl Default for ChainView {
    fn default() -> Self {
        Self {
            stage: Stage::Off,
            reachable: false,
            failures: 0,
            error: None,
            info: Value::Null,
            node_self: Value::Null,
            verified_height: None,
            node_label: String::new(),
            storage_bytes: None,
            free_disk: None,
        }
    }
}

/// What the window thread can be asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiCmd {
    /// The main window, shown again and brought to the front.
    ShowMain,
}

pub type UiHook = Box<dyn Fn(UiCmd) -> bool + Send + Sync>;

pub struct App {
    pub opts: Options,
    pub network: Network,
    /// The network exists (false for mainnet before its launch).
    pub launched: bool,
    pub dir: PathBuf,
    pub token: String,
    pub(crate) companion: Mutex<crate::companion::Session>,
    pub(crate) incoming: Mutex<crate::incoming::Pool>,
    pub(crate) receipt_feed: Mutex<Option<crate::receipt_events::Feed>>,
    pub(crate) market_gate: Mutex<()>,
    pub(crate) plan_signature: Mutex<Option<crate::plans::SignatureReview>>,
    pub(crate) market_session: Mutex<crate::market::MarketSession>,
    pub(crate) bitcoin_review: Mutex<Option<crate::bitcoin::Review>>,
    pub(crate) bitcoin_gate: Mutex<()>,
    pub origin: Mutex<String>,
    pub settings: Mutex<Settings>,
    pub vault: Mutex<Vault>,
    /// The active wallet, when it is unlocked: the one the page shows, sends
    /// from and receives to.
    pub session: Mutex<Option<Session>>,
    /// The page's copy of the active wallet, replaced after every sync, so a
    /// request never waits for a wallet that is busy signing.
    pub snapshot: Mutex<Option<Value>>,
    /// The other unlocked wallets, by id.
    pub parked: Mutex<BTreeMap<String, Arc<Parked>>>,
    /// Where a deleted wallet goes unless it is deleted for good.
    pub trash: Mutex<Arc<dyn crate::vault::Trash>>,
    pub chain: Mutex<ChainView>,
    pub dna: Dna,
    pub miner: Miner,
    pub miner_account: Mutex<Option<Value>>,
    /// The chain source in use, with the node and mode it is for.
    chain_source: Mutex<Option<(String, NodeSource)>>,
    pub plan: Mutex<Option<PendingPlan>>,
    pub signing: Signing,
    pub update: Mutex<UpdateState>,
    /// The release the last look verified, and its file once downloaded.
    pub pending: Mutex<Option<crate::update::Pending>>,
    /// The one updater of this wallet (it keeps the sources' validators).
    pub live_updater: crate::update::Live,
    /// At most one look, download or installer start at a time.
    pub update_gate: qubiqoin_update::schedule::Gate,
    /// When the next automatic look is due.
    update_schedule: Mutex<qubiqoin_update::schedule::Schedule>,
    /// The wallet is installing an update: no wallet operation may begin,
    /// and quitting keeps what mining has to resume.
    pub updating: AtomicBool,
    /// Since when "Updating to x.y.z" is shown.
    install_notice: Mutex<Option<Instant>>,
    /// No automatic installation is attempted before this.
    install_not_before: Mutex<Option<Instant>>,
    pub qid_jobs: Mutex<Vec<crate::qidjobs::Job>>,
    pub log: Log,
    pub quit: tokio::sync::Notify,
    pub quitting: AtomicBool,
    last_input: Mutex<Instant>,
    pub sync_error: Mutex<Option<String>>,
    pub ui: Mutex<Option<UiHook>>,
    /// The positions of the recovery phrase the owner was asked to type
    /// back, and the wallet they were asked for.
    pub quiz: Mutex<Option<(String, Vec<usize>)>>,
    rounds: AtomicU64,
    resume_done: AtomicBool,
}

impl App {
    pub fn new(opts: Options, launcher: Arc<dyn Launcher>) -> anyhow::Result<Arc<Self>> {
        let network = opts.network;
        let dir = settings::network_dir(&opts.base_dir, network);
        std::fs::create_dir_all(&dir)?;
        let token = hex::encode(rand::random::<[u8; 32]>());
        let mut loaded = settings::load(&dir);
        // The window opens after serve() asks for DNA. Gate that first start
        // here so selecting Light never starts a local block download.
        // Shutdown saves this flag too, even if the picker was dismissed.
        loaded.dna_setup_pending = network == Network::Mainnet
            && network.params().is_launched()
            && (loaded.dna_setup_pending
                || (!opts.headless
                    && !opts.fixture
                    && ["settings.json", "wallets.json", "wallets", "dna"]
                        .iter()
                        .all(|name| !dir.join(name).exists())));
        let schedule =
            qubiqoin_update::schedule::Schedule::new(loaded.update_interval(), Instant::now());
        let app = Arc::new(Self {
            network,
            launched: network.params().is_launched(),
            live_updater: crate::update::Live::new(),
            update_gate: qubiqoin_update::schedule::Gate::new(),
            update_schedule: Mutex::new(schedule),
            updating: AtomicBool::new(false),
            install_notice: Mutex::new(None),
            install_not_before: Mutex::new(None),
            settings: Mutex::new(loaded),
            vault: Mutex::new(Vault::load(&dir)),
            session: Mutex::new(None),
            snapshot: Mutex::new(None),
            parked: Mutex::new(BTreeMap::new()),
            trash: Mutex::new(Arc::new(crate::vault::RecycleBin)),
            chain: Mutex::new(ChainView::default()),
            dna: Dna::new(launcher.clone()),
            miner: Miner::new(launcher),
            miner_account: Mutex::new(None),
            chain_source: Mutex::new(None),
            plan: Mutex::new(None),
            signing: Signing::default(),
            update: Mutex::new(crate::update::initial_state()),
            pending: Mutex::new(None),
            qid_jobs: Mutex::new(crate::qidjobs::load(&dir)),
            log: Log::new(&dir),
            quit: tokio::sync::Notify::new(),
            quitting: AtomicBool::new(false),
            last_input: Mutex::new(Instant::now()),
            sync_error: Mutex::new(None),
            ui: Mutex::new(None),
            quiz: Mutex::new(None),
            rounds: AtomicU64::new(0),
            resume_done: AtomicBool::new(false),
            origin: Mutex::new(String::new()),
            companion: Mutex::default(),
            incoming: Mutex::default(),
            receipt_feed: Mutex::default(),
            market_gate: Mutex::new(()),
            plan_signature: Mutex::new(None),
            market_session: Mutex::default(),
            bitcoin_review: Mutex::new(None),
            bitcoin_gate: Mutex::new(()),
            token,
            dir,
            opts,
        });
        app.log.line(
            "wallet_started",
            &[
                ("version", &env!("CARGO_PKG_VERSION")),
                ("network", &network.as_str()),
                ("launched", &app.launched),
            ],
        );
        Ok(app)
    }

    pub fn devnet(&self) -> bool {
        self.network == Network::Devnet
    }

    // ---- The DNA ----

    pub fn dna_config(&self) -> DnaConfig {
        let s = self.settings.lock();
        let p = self.network.params();
        DnaConfig {
            program: sibling("qubiqoind"),
            network: self.network,
            data_dir: self.dir.join("dna"),
            api_port: self.opts.dna_api_port.unwrap_or(p.api_port),
            p2p_port: self.opts.dna_p2p_port.unwrap_or(p.p2p_port),
            allow_inbound: s.allow_inbound,
            upnp: s.upnp,
            peers: s.manual_peers.clone(),
            geo_db: std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().and_then(crate::dna::geo_table)),
        }
    }

    /// Starts or stops the wallet's own DNA as the settings say. Full DNA is
    /// the default; Light DNA runs no DNA. Wallet data is never touched.
    pub fn apply_dna_mode(&self) {
        if !self.launched {
            return;
        }
        let mode = {
            let s = self.settings.lock();
            if s.dna_setup_pending {
                return;
            }
            s.dna_mode
        };
        match mode {
            DnaMode::Full => {
                self.dna.start(self.dna_config());
                self.log.line("dna_wanted", &[("mode", &"full")]);
            }
            DnaMode::Light => {
                let outcome = self.dna.stop();
                self.log
                    .line("dna_stopped", &[("how", &format!("{outcome:?}"))]);
            }
        }
        self.forget_node_view();
    }

    /// What was known about the node the wallet read from is forgotten (the
    /// node changed or is being started again); the disk is the same.
    fn forget_node_view(&self) {
        let mut chain = self.chain.lock();
        let (free_disk, storage_bytes) = (chain.free_disk, chain.storage_bytes);
        *chain = ChainView {
            free_disk,
            storage_bytes,
            stage: if self.settings.lock().dna_mode == DnaMode::Full {
                Stage::StartingDna
            } else {
                Stage::CheckingNetwork
            },
            ..ChainView::default()
        };
    }

    /// The DNA's settings changed (inbound connections, a peer added by
    /// hand): it is started again with them. Nothing happens in Light DNA.
    pub fn restart_dna(&self) {
        {
            let s = self.settings.lock();
            if !self.launched || s.dna_setup_pending || s.dna_mode != DnaMode::Full {
                return;
            }
        }
        let cfg = self.dna_config();
        if self.dna.config().as_ref() == Some(&cfg) && self.dna.view().wanted {
            return;
        }
        self.dna.start(cfg);
        self.forget_node_view();
    }

    /// The verified chain belongs to one node and one mode; with another
    /// node, or after a change of mode, a new source verifies it again from
    /// the genesis block.
    pub fn forget_source(&self) {
        *self.chain_source.lock() = None;
    }

    /// The node the wallet reads from now, as a chain source.
    ///
    /// Full DNA: the wallet's own DNA, once it says it is ready. Light DNA:
    /// the first configured node. In both, every header is verified here.
    /// The source is kept for as long as the node and the mode stay the
    /// same, so that headers are verified once.
    /// Must not be called on a thread of the async runtime.
    pub fn source(&self) -> Result<NodeSource, String> {
        if !self.launched {
            return Err("The QUBIQOIN Network has not launched yet.".into());
        }
        let (mode, light) = {
            let s = self.settings.lock();
            if s.dna_setup_pending {
                return Err("Choose Full DNA or Light DNA to connect.".into());
            }
            (s.dna_mode, s.light_nodes.first().cloned())
        };
        let (key, url) = match mode {
            DnaMode::Full => {
                if !self.dna.is_ready() {
                    return Err("Your DNA is starting.".into());
                }
                let url = self.dna_config().api_url();
                (format!("full {url}"), url)
            }
            DnaMode::Light => {
                let Some(url) = light else {
                    return Err(
                        "Light DNA needs the address of a node to read from. Add one on the DNA tab."
                            .into(),
                    );
                };
                (format!("light {url}"), url)
            }
        };
        let mut slot = self.chain_source.lock();
        if let Some((k, s)) = slot.as_ref()
            && *k == key
            // A node that served data failing verification is never asked
            // again by its source. Reopen only the locally verified headers.
            && !s.dropped()
        {
            return Ok(s.clone());
        }
        let made = match mode {
            DnaMode::Full => NodeSource::local(&url, self.network),
            DnaMode::Light if self.network == Network::Mainnet => NodeSource::remote_stored(
                &url,
                self.network,
                Some(self.dir.join("light-headers.dat")),
            ),
            DnaMode::Light => NodeSource::remote(&url, self.network),
        }
        .map_err(|e| e.to_string())?;
        *slot = Some((key, made.clone()));
        Ok(made)
    }

    /// The address the miner asks for work: the same node the wallet reads
    /// from.
    pub fn miner_node_url(&self) -> Result<String, String> {
        let s = self.settings.lock();
        if s.dna_setup_pending {
            return Err("Choose Full DNA or Light DNA to connect.".into());
        }
        if s.uses_project_node() {
            return Err(
                "The project node does not offer mining. Switch to Full DNA to mine.".into(),
            );
        }
        match s.dna_mode {
            DnaMode::Full => {
                drop(s);
                Ok(self.dna_config().api_url())
            }
            DnaMode::Light => s.light_nodes.first().cloned().ok_or_else(|| {
                "Light DNA has no node to read from. Add one on the DNA tab.".to_string()
            }),
        }
    }

    // ---- Locking ----

    /// A person did something in the window.
    pub fn touch(&self) {
        *self.last_input.lock() = Instant::now();
    }

    pub fn idle(&self) -> Duration {
        self.last_input.lock().elapsed()
    }

    /// Seconds until the active wallet locks itself, while it is unlocked;
    /// `None` when it is locked or never locks itself.
    pub fn locks_in(&self) -> Option<u64> {
        if self.snapshot.lock().is_none() {
            return None;
        }
        let limit = self.settings.lock().auto_lock()?;
        Some(limit.as_secs().saturating_sub(self.idle().as_secs()))
    }

    /// Seconds until the unlocked wallet `id` locks itself. The active one
    /// counts from the last input in the window, another one from the moment
    /// it stopped being active.
    pub fn locks_in_of(&self, id: &str) -> Option<u64> {
        if self.active_id().as_deref() == Some(id) {
            return self.locks_in();
        }
        let since = self.parked.lock().get(id).map(|p| p.since)?;
        let limit = self.settings.lock().auto_lock()?;
        Some(limit.as_secs().saturating_sub(since.elapsed().as_secs()))
    }

    /// Whether a wallet that has been idle this long must lock.
    pub fn should_lock(idle: Duration, auto_lock_minutes: u32, signing: bool) -> bool {
        !signing
            && auto_lock_minutes != settings::AUTO_LOCK_NEVER
            && idle >= Duration::from_secs(u64::from(auto_lock_minutes) * 60)
    }

    /// The id of the active wallet while it is unlocked.
    pub fn active_id(&self) -> Option<String> {
        self.snapshot
            .lock()
            .as_ref()
            .and_then(|s| s["id"].as_str().map(str::to_string))
    }

    /// Every unlocked wallet: the active one first.
    pub fn unlocked_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.active_id().into_iter().collect();
        ids.extend(self.parked.lock().keys().cloned());
        ids
    }

    pub fn is_unlocked(&self, id: &str) -> bool {
        self.active_id().as_deref() == Some(id) || self.parked.lock().contains_key(id)
    }

    /// The balance ([`balance_of`]) and scanned height of the unlocked wallet
    /// `id`, read in place: the list of wallets does not copy whole snapshots.
    pub fn balance_by_id(&self, id: &str) -> Option<(Value, Option<u64>)> {
        let of = |s: &Value| (balance_of(s), s["height"].as_u64());
        if let Some(s) = self.snapshot.lock().as_ref()
            && s["id"] == id
        {
            return Some(of(s));
        }
        let p = self.parked.lock().get(id).cloned()?;
        let s = p.snapshot.lock();
        Some(of(&s))
    }

    /// The page's copy of the unlocked wallet `id`.
    pub fn snapshot_by_id(&self, id: &str) -> Option<Value> {
        if let Some(s) = self.snapshot.lock().as_ref()
            && s["id"] == id
        {
            return Some(s.clone());
        }
        let p = self.parked.lock().get(id).cloned()?;
        let s = p.snapshot.lock().clone();
        Some(s)
    }

    /// The active wallet stops being active and stays unlocked, among the
    /// parked ones; its own timer starts now. Refused while it signs.
    fn park_active(&self) -> Result<(), String> {
        if self.signing.is_active() {
            return Err("The wallet is signing. Wait for it to finish.".into());
        }
        let Some(mut guard) = self.session.try_lock_for(Duration::from_secs(3)) else {
            return Err("The wallet is busy. Try again in a moment.".into());
        };
        let Some(session) = guard.take() else {
            return Ok(());
        };
        self.market_session.lock().reset();
        let snapshot = self
            .snapshot
            .lock()
            .take()
            .unwrap_or_else(|| self.snapshot_of(&session));
        let id = session.id.clone();
        let parked = Arc::new(Parked {
            session: Mutex::new(Some(session)),
            snapshot: Mutex::new(snapshot),
            since: Instant::now(),
            sync_error: Mutex::new(self.sync_error.lock().take()),
        });
        self.parked.lock().insert(id.clone(), parked);
        drop(guard);
        // A plan under review belongs to the wallet that made it.
        *self.plan.lock() = None;
        *self.plan_signature.lock() = None;
        self.signing.reset();
        self.log.line("wallet_parked", &[("wallet", &id)]);
        *self.companion.lock() = Default::default();
        *self.bitcoin_review.lock() = None;
        Ok(())
    }

    /// Makes `id` the active wallet. An unlocked one takes the place of the
    /// active wallet, which stays unlocked; a locked one is selected and its
    /// password is asked for. Nothing here locks a wallet.
    pub fn activate(&self, id: &str) -> Result<(), String> {
        if self.vault.lock().entry(id).is_none() {
            return Err("No such wallet.".into());
        }
        if self.active_id().as_deref() != Some(id) {
            if self.signing.is_active() {
                return Err("The wallet is signing. Wait for it to finish.".into());
            }
            let parked = self.parked.lock().remove(id);
            match parked {
                Some(p) => {
                    let Some(mut inner) = p.session.try_lock_for(Duration::from_secs(5)) else {
                        self.parked.lock().insert(id.to_string(), p);
                        return Err(
                            "That wallet is busy catching up. Try again in a moment.".into()
                        );
                    };
                    let session = inner.take();
                    drop(inner);
                    match session {
                        Some(session) => {
                            if let Err(e) = self.park_active() {
                                *p.session.lock() = Some(session);
                                self.parked.lock().insert(id.to_string(), p);
                                return Err(e);
                            }
                            *self.sync_error.lock() = p.sync_error.lock().take();
                            self.install_session(session);
                        }
                        None => self.park_active()?,
                    }
                }
                None => self.park_active()?,
            }
        }
        self.vault
            .lock()
            .set_active(id)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Makes a wallet that was just opened with its password the active
    /// one; the wallet that was active stays unlocked. Refused for a file of
    /// another network (wallets of two networks are never open together), a
    /// file that holds other keys than the list says, and above
    /// [`MAX_UNLOCKED`].
    pub fn open_wallet(&self, id: &str, wallet: Wallet) -> Result<(), String> {
        if wallet.network() != self.network {
            return Err(format!(
                "This wallet file is for {}, and the wallet runs on {} now. Wallets of different networks are never open together: start the wallet on {} to use this one.",
                wallet.network().params().name,
                self.network.params().name,
                wallet.network().params().name,
            ));
        }
        let own: String = hex::encode(wallet.wallet_id()).chars().take(16).collect();
        if own != id {
            return Err(
                "This file holds another wallet than the list says. It was not opened.".into(),
            );
        }
        let open = self.unlocked_ids();
        if !open.iter().any(|x| x == id) && open.len() >= MAX_UNLOCKED {
            return Err(format!(
                "At most {MAX_UNLOCKED} wallets can be unlocked at the same time. Lock one first."
            ));
        }
        if self.parked.lock().contains_key(id) || self.active_id().as_deref() == Some(id) {
            // Unlocked already: the copy in memory is the current one.
            return self.activate(id);
        }
        self.park_active()?;
        self.open_session(id, wallet);
        let _ = self.vault.lock().set_active(id);
        Ok(())
    }

    /// Locks one wallet, the active one or another; no other wallet is
    /// touched. False when it was not unlocked or is busy (signing).
    pub fn lock_one(&self, id: &str, why: &str) -> bool {
        if self.active_id().as_deref() == Some(id) {
            return self.lock_wallet(why);
        }
        let Some(p) = self.parked.lock().remove(id) else {
            return false;
        };
        let Some(mut inner) = p.session.try_lock_for(Duration::from_secs(3)) else {
            self.parked.lock().insert(id.to_string(), p);
            return false;
        };
        if let Some(session) = inner.take() {
            if let Err(e) = session.wallet.save() {
                self.log.line("wallet_save_failed", &[("why", &e)]);
            }
            // wallet-core wipes the keys when the wallet is dropped.
            drop(session);
        }
        self.log
            .line("wallet_locked", &[("wallet", &id), ("why", &why)]);
        true
    }

    /// Locks every unlocked wallet (quitting, installing an update, "Lock
    /// all"). Returns how many were locked.
    pub fn lock_all(&self, why: &str) -> usize {
        let mut n = usize::from(self.lock_wallet(why));
        let ids: Vec<String> = self.parked.lock().keys().cloned().collect();
        for id in ids {
            n += usize::from(self.lock_one(&id, why));
        }
        n
    }

    /// Saves and forgets the active wallet: its keys leave this process's
    /// memory (wallet-core wipes them when the wallet is dropped). The miner
    /// keeps running: it only ever had the payout address. The other
    /// unlocked wallets stay as they are.
    pub fn lock_wallet(&self, why: &str) -> bool {
        // A wallet that is signing is not interrupted: the caller is told.
        let Some(mut guard) = self.session.try_lock_for(Duration::from_secs(3)) else {
            return false;
        };
        let Some(session) = guard.take() else {
            return false;
        };
        self.market_session.lock().reset();
        drop(guard);
        if let Err(e) = session.wallet.save() {
            self.log.line("wallet_save_failed", &[("why", &e)]);
        }
        let id = session.id.clone();
        drop(session);
        *self.snapshot.lock() = None;
        *self.companion.lock() = Default::default();
        *self.bitcoin_review.lock() = None;
        *self.plan.lock() = None;
        *self.plan_signature.lock() = None;
        self.signing.reset();
        self.log
            .line("wallet_locked", &[("wallet", &id), ("why", &why)]);
        true
    }

    /// Makes `wallet` the active one, in the place of whatever was there:
    /// callers park or lock the active wallet first ([`App::open_wallet`]).
    pub fn open_session(&self, id: &str, wallet: Wallet) {
        self.install_session(Session {
            id: id.to_string(),
            wallet,
            reorged: BTreeMap::new(),
        });
    }

    fn install_session(&self, mut session: Session) {
        session.wallet.set_spend_unconfirmed_change(true);
        session
            .wallet
            .set_unconfirmed_change_allowlist(Some(Default::default()));
        self.remember_mining_address(&mut session);
        // Always one receiving address that nobody has paid yet.
        let has_fresh = session.wallet.addresses().iter().any(|a| {
            a.path.purpose == qubiqoin_wallet_core::keys::Purpose::Receive
                && a.issued
                && !a.used
                && !crate::incoming::reserved(&session.wallet, &a.address)
        });
        if !has_fresh && session.wallet.new_address(None).is_ok() {
            let _ = session.wallet.save();
        }
        *self.snapshot.lock() = Some(self.snapshot_of(&session));
        {
            let mut guard = self.session.lock();
            self.market_session.lock().reset();
            *guard = Some(session);
        }
        *self.plan.lock() = None;
        *self.plan_signature.lock() = None;
        self.signing.reset();
        self.touch();
    }

    /// The mining address is public; the registry keeps it so that mining
    /// can go on (and resume) while the wallet is locked.
    fn remember_mining_address(&self, session: &mut Session) {
        let Ok(address) = session.wallet.mining_address() else {
            return;
        };
        let address = address.encode();
        let mut v = self.vault.lock();
        if let Some(e) = v.entry_mut(&session.id)
            && e.mining_address.as_deref() != Some(address.as_str())
        {
            e.mining_address = Some(address);
            let _ = v.save();
        }
    }

    pub fn snapshot_of(&self, session: &Session) -> Value {
        let mut snap = view::snapshot(&session.wallet, &session.reorged);
        let v = self.vault.lock();
        if let (Some(o), Some(e)) = (snap.as_object_mut(), v.entry(&session.id)) {
            o.insert("id".into(), json!(e.id));
            o.insert("name".into(), json!(e.name));
            o.insert("backup_confirmed".into(), json!(e.backup_confirmed));
        }
        snap
    }

    // ---- The background round ----

    fn look_at_node(&self, source: &Result<NodeSource, String>) {
        let dna = self.dna.view();
        let full = self.settings.lock().dna_mode == DnaMode::Full;
        let mut view = self.chain.lock().clone();
        match source {
            Err(why) => {
                view.reachable = false;
                view.stage = if !self.launched {
                    Stage::Off
                } else if full {
                    match dna.phase {
                        DnaPhase::Failed | DnaPhase::Restarting => Stage::Failed,
                        _ => Stage::StartingDna,
                    }
                } else {
                    Stage::Off
                };
                view.error = dna.problem.clone().or_else(|| Some(why.clone()));
            }
            Ok(s) => {
                view.node_label = s.label();
                // The network and the genesis block are checked in `info`;
                // then the headers that are new are verified.
                match s.info().and_then(|info| s.refresh().map(|r| (info, r.tip))) {
                    Ok((info, tip)) => {
                        view.reachable = true;
                        view.failures = 0;
                        view.error = None;
                        view.verified_height = Some(tip.height);
                        // Every header the node has is verified here; the
                        // wallet's own DNA must also have caught up with
                        // its peers.
                        let verified = info["height"].as_u64().is_some_and(|h| tip.height >= h);
                        let synced =
                            verified && (!full || info["synced"].as_bool().unwrap_or(false));
                        view.stage = if synced {
                            Stage::Ready
                        } else {
                            Stage::VerifyingHeaders
                        };
                        view.info = info;
                        if full {
                            view.node_self = s.get_json("/v1/node/self").unwrap_or(Value::Null);
                        } else {
                            view.node_self = Value::Null;
                        }
                    }
                    Err(e) => {
                        view.reachable = false;
                        view.failures = view.failures.saturating_add(1);
                        view.error = Some(clean_text(&e.to_string(), 300));
                        view.stage = if full && view.info.is_null() {
                            Stage::CheckingNetwork
                        } else {
                            Stage::Failed
                        };
                    }
                }
            }
        }
        *self.chain.lock() = view;
    }

    /// Brings one unlocked wallet up to date. Returns why it could not.
    fn sync_wallet(&self, session: &mut Session, source: &NodeSource) -> Option<String> {
        let before: BTreeMap<String, (u64, HistoryKind, u64)> = session
            .wallet
            .state()
            .history
            .iter()
            .map(|e| {
                (
                    hex::encode(e.txid),
                    (e.height, e.kind, e.received.max(e.spent)),
                )
            })
            .collect();
        let next_before = session.wallet.next_height();
        let pending_before = session.wallet.pending().len();
        match session.wallet.sync(source) {
            Ok(report) => {
                let now: Vec<String> = session
                    .wallet
                    .state()
                    .history
                    .iter()
                    .map(|e| hex::encode(e.txid))
                    .collect();
                if let Some(to) = report.rewound_to {
                    for (id, (height, kind, amount)) in &before {
                        if *height > to && !now.contains(id) {
                            session.reorged.insert(
                                id.clone(),
                                ReorgNote {
                                    height: *height,
                                    kind: *kind,
                                    amount: *amount,
                                },
                            );
                        }
                    }
                    self.log.line("chain_reorganised", &[("back_to", &to)]);
                }
                session.reorged.retain(|id, _| !now.contains(id));
                if session.wallet.next_height() != next_before || report.rewound_to.is_some() {
                    crate::spend::resend_pending(session, source);
                }
                crate::spend::refresh_change(session, source);
                let mut changed = session.wallet.next_height() != next_before
                    || session.wallet.pending().len() != pending_before
                    || report.outputs_found > 0
                    || report.outputs_spent > 0;
                // Always one receiving address that nobody has paid yet.
                let has_fresh = session.wallet.addresses().iter().any(|a| {
                    a.path.purpose == qubiqoin_wallet_core::keys::Purpose::Receive
                        && a.issued
                        && !a.used
                        && !crate::incoming::reserved(&session.wallet, &a.address)
                });
                if !has_fresh && session.wallet.new_address(None).is_ok() {
                    changed = true;
                }
                changed |= crate::qidjobs::step(self, session, source);
                if changed && let Err(e) = session.wallet.save() {
                    return Some(format!("The wallet file could not be written: {e}"));
                }
                None
            }
            Err(e) => Some(clean_text(&e.to_string(), 300)),
        }
    }

    /// The unlocked wallets that are not active are brought up to date one
    /// after the other against the same node. One that is busy (being
    /// switched to or locked right now) waits for the next round.
    fn sync_parked(&self, source: &NodeSource) {
        let list: Vec<Arc<Parked>> = self.parked.lock().values().cloned().collect();
        for p in list {
            if self.quitting.load(Ordering::SeqCst) || self.updating.load(Ordering::SeqCst) {
                return;
            }
            let Some(mut inner) = p.session.try_lock() else {
                continue;
            };
            let Some(session) = inner.as_mut() else {
                continue;
            };
            let error = self.sync_wallet(session, source);
            *p.snapshot.lock() = self.snapshot_of(session);
            *p.sync_error.lock() = error;
        }
    }

    /// Locks every wallet whose own time without use has run out.
    fn auto_lock(&self) {
        let minutes = self.settings.lock().auto_lock_minutes;
        if self.snapshot.lock().is_some()
            && Self::should_lock(self.idle(), minutes, self.signing.is_active())
        {
            self.lock_wallet("idle");
        }
        let due: Vec<String> = self
            .parked
            .lock()
            .iter()
            .filter(|(_, p)| Self::should_lock(p.since.elapsed(), minutes, false))
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.lock_one(&id, "idle");
        }
    }

    fn look_at_miner_account(&self, source: &NodeSource) {
        let address = {
            let v = self.vault.lock();
            v.active().and_then(|e| e.mining_address.clone())
        };
        let Some(address) = address else {
            *self.miner_account.lock() = None;
            return;
        };
        let account = source
            .get_json(&format!("/v1/miner/{address}"))
            .ok()
            .map(|v| {
                json!({
                    "address": address,
                    "unpaid": v["unpaid"].as_u64().unwrap_or(0),
                    "since": v["since"].as_u64(),
                    "next_payout_height": v["next_payout_height"].as_u64(),
                    "recent_shares": v["recent_shares"].as_u64().unwrap_or(0),
                    "recent_blocks": v["recent_blocks"].as_u64().unwrap_or(0),
                    "estimated_share_ppm": v["estimated_share_ppm"].as_u64(),
                    "window": v["window"].as_u64(),
                })
            });
        *self.miner_account.lock() = account;
    }

    /// Mining resumes after a restart only if it was running when the wallet
    /// stopped, the node is ready, and either the owner turned that on or
    /// the wallet stopped it to install an update. Once.
    fn maybe_resume_mining(&self) {
        if self.resume_done.load(Ordering::SeqCst) {
            return;
        }
        let m = self.settings.lock().mining.clone();
        if !((m.resume || m.resume_after_update) && m.was_running) {
            self.resume_done.store(true, Ordering::SeqCst);
            self.forget_resume_after_update();
            return;
        }
        if self.chain.lock().stage != Stage::Ready {
            return;
        }
        self.resume_done.store(true, Ordering::SeqCst);
        self.forget_resume_after_update();
        let address = {
            let v = self.vault.lock();
            v.active().and_then(|e| e.mining_address.clone())
        };
        let Some(address) = address else {
            return;
        };
        let backend = if m.backend.is_empty() {
            "cpu".to_string()
        } else {
            m.backend.clone()
        };
        match self.start_miner(&address, &backend, m.max_cpu, m.threads) {
            Ok(()) => self.log.line("mining_resumed", &[("backend", &backend)]),
            Err(e) => self.log.line("mining_resume_failed", &[("why", &e)]),
        }
    }

    /// The one resumption after an update is used up.
    fn forget_resume_after_update(&self) {
        let mut s = self.settings.lock();
        if s.mining.resume_after_update {
            s.mining.resume_after_update = false;
            let _ = settings::save(&self.dir, &s);
        }
    }

    /// Starts the miner. Called only from the Start button's request and
    /// from [`App::maybe_resume_mining`].
    pub fn start_miner(
        &self,
        address: &str,
        backend: &str,
        max_cpu: u32,
        threads: u32,
    ) -> Result<(), String> {
        let cfg = MinerConfig {
            program: sibling("qubiqoin-miner"),
            node_url: self.miner_node_url()?,
            address_file: self.dir.join("miner-address.txt"),
            address: address.to_string(),
            backend: backend.to_string(),
            max_cpu,
            threads,
        };
        self.miner.start(&cfg)?;
        let mut s = self.settings.lock();
        s.mining.backend = backend.to_string();
        s.mining.max_cpu = max_cpu.clamp(1, 100);
        s.mining.threads = threads;
        s.mining.was_running = true;
        let _ = settings::save(&self.dir, &s);
        Ok(())
    }

    pub fn stop_miner(&self) -> crate::proc::StopOutcome {
        let outcome = self.miner.stop();
        let mut s = self.settings.lock();
        if s.mining.was_running {
            s.mining.was_running = false;
            let _ = settings::save(&self.dir, &s);
        }
        outcome
    }

    /// One round of background work. Runs on its own thread every two
    /// seconds.
    pub fn round(&self) {
        if !self.launched {
            return;
        }
        if self.settings.lock().dna_setup_pending {
            self.auto_lock();
            return;
        }
        let n = self.rounds.fetch_add(1, Ordering::SeqCst);
        self.dna.tick(Instant::now());
        self.miner.tick();
        let source = self.source();
        self.look_at_node(&source);
        if n.is_multiple_of(15) {
            let dir = self.dir.join("dna");
            let free = fs4::available_space(&self.dir).ok();
            let used = dir_size(&dir);
            let mut c = self.chain.lock();
            c.free_disk = free;
            c.storage_bytes = used;
        }
        let reachable = self.chain.lock().reachable;
        if let Ok(source) = &source
            && reachable
        {
            if !self.signing.is_active()
                && let Some(mut guard) = self.session.try_lock()
                && let Some(session) = guard.as_mut()
            {
                let error = self.sync_wallet(session, source);
                *self.sync_error.lock() = error;
                *self.snapshot.lock() = Some(self.snapshot_of(session));
            }
            self.sync_parked(source);
            self.look_at_miner_account(source);
            self.maybe_resume_mining();
        }
        if n.is_multiple_of(5) {
            let added = {
                let mut v = self.vault.lock();
                let added = v.adopt_files();
                if !added.is_empty() {
                    let _ = v.save();
                }
                added
            };
            for id in added {
                self.log.line("wallet_file_found", &[("wallet", &id)]);
            }
        }
        self.auto_lock();
    }

    /// Everything the wallet started is ended in order: the miner first
    /// (asked, waited for, killed as the last resort), then the DNA the same
    /// way; the open wallet is saved and forgotten.
    pub fn shutdown(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        let was_mining = self.miner.is_running();
        let miner = self.miner.stop();
        // What "resume mining" reads at the next start. For an update,
        // `stop_for_install` wrote it already, before the miner stopped.
        if !self.updating.load(Ordering::SeqCst) {
            let mut s = self.settings.lock();
            s.mining.was_running = was_mining;
            let _ = settings::save(&self.dir, &s);
        }
        self.lock_all("quit");
        let dna = self.dna.stop();
        self.log.line(
            "wallet_stopped",
            &[
                ("miner", &format!("{miner:?}")),
                ("dna", &format!("{dna:?}")),
            ],
        );
    }
}

/// Bytes of every file under `dir`, or `None` when it cannot be read.
fn dir_size(dir: &std::path::Path) -> Option<u64> {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).ok()? {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Some(total)
}

impl App {
    /// Looks for a newer release and keeps what was found. With automatic
    /// updates on, and only in a wallet that can install by itself
    /// (`install::offer`), the file of a newer release is downloaded and
    /// verified as well. Nothing is started here: that is `install::run`,
    /// after a click or at a safe moment ([`App::maybe_install_update`]).
    /// Without a release key this returns at once: no request, no file.
    pub fn look_for_update(&self) -> UpdateState {
        self.look_for_update_once().0
    }

    /// [`App::look_for_update`], and how it went for the schedule. While
    /// another look, a download, an installer start or an installation
    /// runs, nothing is done (`None`).
    fn look_for_update_once(&self) -> (UpdateState, Option<qubiqoin_update::schedule::Outcome>) {
        use crate::update::Pending;
        use qubiqoin_update::schedule::Outcome;
        let Some(_gate) = self.update_gate.try_enter() else {
            return (self.update.lock().clone(), None);
        };
        if self.updating.load(Ordering::SeqCst) {
            return (self.update.lock().clone(), None);
        }
        let automatic = self.settings.lock().auto_update;
        let found = crate::update::check(&self.live_updater, &self.dir, self.network, automatic);
        if let Some(why) = &found.ignored_state {
            self.log.line("update_state_ignored", &[("why", why)]);
        }
        let mut outcome = if matches!(found.state, UpdateState::CouldNotCheck { .. }) {
            Outcome::Failure
        } else {
            Outcome::Success
        };
        let mut state = found.state;
        let mut slot = self.pending.lock();
        // A file that was verified for exactly this release is kept.
        let kept = match (slot.take(), &found.release) {
            (Some(old), Some(new)) if old.release.manifest_digest() == new.manifest_digest() => {
                old.file
            }
            _ => None,
        };
        *slot = found.release.map(|release| Pending {
            release,
            file: kept,
        });
        if let Some(p) = slot.as_mut() {
            if p.file.is_none()
                && automatic
                && crate::install::offer().is_ok()
                && let Ok(base) = crate::install::updates_dir()
            {
                match crate::update::download(&self.live_updater, &self.dir, &p.release, &base) {
                    Ok(file) => p.file = Some(file),
                    Err(e) => {
                        outcome = Outcome::Failure;
                        self.log.line("update_download_failed", &[("why", &e)]);
                    }
                }
            }
            if p.file.is_some() {
                state = crate::update::ready(&p.release);
            }
        }
        drop(slot);
        *self.update.lock() = state.clone();
        (state, Some(outcome))
    }

    /// One step of the automatic update, every round: the look, when the
    /// schedule says it is due (at start, then every 15 minutes plus up to 5
    /// at random, longer after failures, or as the person chose), and the
    /// installation of a verified release at a safe moment.
    pub fn update_step(&self) {
        let interval = self.settings.lock().update_interval();
        let now = Instant::now();
        let due = {
            let mut schedule = self.update_schedule.lock();
            schedule.set_interval(interval, now);
            schedule.due(now)
        };
        if due {
            let (_, outcome) = self.look_for_update_once();
            if let Some(outcome) = outcome {
                self.update_schedule.lock().record(
                    outcome,
                    Instant::now(),
                    qubiqoin_update::schedule::random_jitter(),
                );
            }
        }
        self.maybe_install_update(crate::install::offer(), &|app: &App| {
            crate::install::run(app, &crate::install::OsStarter)
        });
    }

    /// The automatic installation. With automatic updates on, in a wallet
    /// that can install by itself (`offer`), and with a verified file at
    /// hand: when the safe moment (`update::safe_moment`) holds, "Updating to
    /// x.y.z" is shown and no wallet operation can begin; if it still holds
    /// [`crate::update::NOTICE_BEFORE_INSTALL`] later, `install::run` starts
    /// the installer. If the moment ends during the notice (the person
    /// clicks, a plan appears), the notice is withdrawn. Returns what `run`
    /// (`install::run` for the running wallet) answered, when it was called.
    pub fn maybe_install_update(
        &self,
        offer: Result<(), crate::install::Refusal>,
        run: &dyn Fn(&App) -> Result<String, crate::install::Refusal>,
    ) -> Option<Result<String, crate::install::Refusal>> {
        use crate::update::{Moment, NOTICE_BEFORE_INSTALL, safe_moment};
        let automatic = self.settings.lock().auto_update;
        let release = {
            let pending = self.pending.lock();
            pending
                .as_ref()
                .filter(|p| p.file.is_some())
                .map(|p| p.release.clone())
        };
        let waiting = self
            .install_not_before
            .lock()
            .is_some_and(|t| Instant::now() < t);
        let Some(release) = release.filter(|_| automatic && offer.is_ok() && !waiting) else {
            self.withdraw_update_notice(None);
            return None;
        };
        // The rule is evaluated while the wallet's lock is held, and the
        // `updating` flag is set under it: an operation that begins after
        // this sees the flag and is refused (`server::with_wallet`).
        let guard = self.session.try_lock();
        // Every unlocked wallet counts: one that is being switched to or
        // locked right now holds its own lock.
        let parked_busy = self.parked_busy();
        let moment = Moment {
            signing: self.signing.is_active(),
            plan_waiting: self.plan.lock().is_some()
                || self
                    .plan_signature
                    .lock()
                    .as_ref()
                    .is_some_and(|r| r.valid())
                || self
                    .bitcoin_review
                    .lock()
                    .as_ref()
                    .is_some_and(|r| r.valid())
                || self.bitcoin_gate.is_locked()
                || self.market_session.lock().review_pending()
                || self.market_gate.is_locked(),
            wallet_busy: guard.is_none() || parked_busy,
            quitting: self.quitting.load(Ordering::SeqCst),
            idle: self.idle(),
            mandatory: release.mandatory(),
        };
        let verdict = safe_moment(&moment);
        let mut notice = self.install_notice.lock();
        match (verdict, *notice) {
            (Err(_), None) => None,
            (Err(why), Some(_)) => {
                drop(notice);
                drop(guard);
                self.withdraw_update_notice(Some(&format!("{why:?}")));
                None
            }
            (Ok(()), None) => {
                self.updating.store(true, Ordering::SeqCst);
                *notice = Some(Instant::now());
                *self.update.lock() = crate::update::installing(&release);
                self.log.line(
                    "update_notice",
                    &[
                        ("version", &release.version().to_string()),
                        ("mandatory", &release.mandatory()),
                    ],
                );
                None
            }
            (Ok(()), Some(since)) if since.elapsed() < NOTICE_BEFORE_INSTALL => None,
            (Ok(()), Some(_)) => {
                *notice = None;
                drop(notice);
                drop(guard);
                let result = run(self);
                if let Err(why) = &result {
                    self.updating.store(false, Ordering::SeqCst);
                    *self.install_not_before.lock() =
                        Some(Instant::now() + crate::update::INSTALL_RETRY_AFTER);
                    self.restore_update_state();
                    self.log
                        .line("update_install_failed", &[("why", &format!("{why:?}"))]);
                }
                Some(result)
            }
        }
    }

    /// An unlocked wallet other than the active one is in use right now
    /// (being brought up to date, switched to or locked).
    fn parked_busy(&self) -> bool {
        self.parked
            .lock()
            .values()
            .any(|p| p.session.try_lock().is_none())
    }

    /// Withdraws "Updating to x.y.z", if it is shown.
    fn withdraw_update_notice(&self, why: Option<&str>) {
        if self.install_notice.lock().take().is_none() {
            return;
        }
        self.updating.store(false, Ordering::SeqCst);
        self.restore_update_state();
        self.log
            .line("update_postponed", &[("why", &why.unwrap_or("settings"))]);
    }

    /// The state of the release at hand, after an installation did not
    /// happen.
    fn restore_update_state(&self) {
        let state = match self.pending.lock().as_ref() {
            Some(p) if p.file.is_some() => crate::update::ready(&p.release),
            Some(p) => UpdateState::Available {
                version: p.release.version().to_string(),
                mandatory: p.release.mandatory(),
                persistent: true,
                release_page: p.release.release_page(),
            },
            None => crate::update::initial_state(),
        };
        *self.update.lock() = state;
    }

    /// Before the installer starts: the miner stops (and is resumed by the
    /// new version if it ran), the open wallet is saved and locked, and the
    /// DNA is asked to stop, which flushes and closes its chain database.
    /// Returns whether mining was running.
    pub fn stop_for_install(&self) -> bool {
        self.updating.store(true, Ordering::SeqCst);
        let was_mining = self.miner.is_running();
        let miner = self.miner.stop();
        {
            let mut s = self.settings.lock();
            s.mining.was_running = was_mining;
            s.mining.resume_after_update = was_mining;
            let _ = settings::save(&self.dir, &s);
        }
        self.lock_all("update");
        let dna = self.dna.stop();
        self.log.line(
            "stopped_for_update",
            &[
                ("miner", &format!("{miner:?}")),
                ("dna", &format!("{dna:?}")),
                ("was_mining", &was_mining),
            ],
        );
        was_mining
    }

    /// The installer could not be started: the DNA starts again, and mining
    /// resumes when the node is ready if it was running.
    pub fn resume_after_failed_install(&self, was_mining: bool) {
        self.updating.store(false, Ordering::SeqCst);
        self.apply_dna_mode();
        if was_mining {
            self.resume_done.store(false, Ordering::SeqCst);
        }
        self.log.line(
            "resumed_after_failed_install",
            &[("was_mining", &was_mining)],
        );
    }
}

#[cfg(test)]
impl App {
    /// TEST ONLY: the last input in the window was `ago` ago.
    pub(crate) fn pretend_idle_for(&self, ago: Duration) {
        let now = Instant::now();
        *self.last_input.lock() = now.checked_sub(ago).unwrap_or(now);
    }

    /// TEST ONLY: the unlocked wallet `id` stopped being active `ago` ago.
    pub(crate) fn pretend_parked_for(&self, id: &str, ago: Duration) {
        let mut map = self.parked.lock();
        if let Some(p) = map.remove(id) {
            let Ok(p) = Arc::try_unwrap(p) else {
                panic!("the parked wallet is in use");
            };
            let now = Instant::now();
            let since = now.checked_sub(ago).unwrap_or(now);
            map.insert(id.to_string(), Arc::new(Parked { since, ..p }));
        }
    }

    /// TEST ONLY: "Updating to" has been shown for `ago`.
    #[cfg_attr(
        not(all(feature = "test-trust-root", windows)),
        allow(dead_code, reason = "used by install::tests::with_the_test_key")
    )]
    pub(crate) fn pretend_notice_shown_for(&self, ago: Duration) {
        if let Some(since) = self.install_notice.lock().as_mut() {
            *since = since.checked_sub(ago).unwrap_or(*since);
        }
    }
}

/// Runs [`App::round`] every two seconds until the wallet quits.
pub fn spawn_background(app: Arc<App>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !app.quitting.load(Ordering::SeqCst) {
            app.round();
            // The look for a release when it is due, and the automatic
            // installation. Without a release key both return at once.
            app.update_step();
            for _ in 0..20 {
                if app.quitting.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::proc::testing::FakeLauncher;

    pub fn options(dir: &std::path::Path, network: Network) -> Options {
        Options {
            network,
            base_dir: dir.to_path_buf(),
            port: 0,
            headless: true,
            fixture: false,
            dna_api_port: Some(42781),
            dna_p2p_port: Some(42780),
        }
    }

    #[test]
    fn the_wallet_locks_after_the_chosen_time_but_not_while_signing() {
        let m = |s| Duration::from_secs(s);
        assert!(!App::should_lock(m(0), 15, false));
        assert!(!App::should_lock(m(15 * 60 - 1), 15, false));
        assert!(App::should_lock(m(15 * 60), 15, false));
        assert!(App::should_lock(m(60), 1, false));
        assert!(
            !App::should_lock(m(3600), 1, true),
            "a signature in progress is finished first"
        );
    }

    #[test]
    fn full_dna_is_started_by_default_and_light_dna_stops_it_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let app = App::new(options(dir.path(), Network::Devnet), launcher.clone()).unwrap();
        assert!(app.launched);
        assert_eq!(app.settings.lock().dna_mode, DnaMode::Full);
        app.apply_dna_mode();
        assert_eq!(launcher.count(), 1, "the wallet starts its own DNA");
        {
            let l = launcher.launched.lock();
            let args = l[0].args.join(" ");
            assert!(args.contains("--network devnet"));
            assert!(args.contains("--rpc 127.0.0.1:42781"));
            assert!(args.contains(&app.dir.join("dna").display().to_string()));
            assert!(
                l[0].program.to_string_lossy().contains("qubiqoind"),
                "{:?}",
                l[0].program
            );
        }
        assert!(app.source().is_err(), "not read from before it is ready");
        // Light DNA: the process is asked to stop; its directory stays.
        app.settings.lock().dna_mode = DnaMode::Light;
        app.apply_dna_mode();
        assert_eq!(app.dna.view().phase, DnaPhase::Off);
        assert_eq!(launcher.launched.lock()[0].state.lock().lines, ["stop"]);
        assert!(app.dir.join("dna").is_dir());
        let e = app.source().err().unwrap();
        assert!(e.contains("needs the address of a node"), "{e}");
        // And back.
        app.settings.lock().dna_mode = DnaMode::Full;
        app.apply_dna_mode();
        assert_eq!(launcher.count(), 2);
    }

    #[test]
    fn mining_does_not_start_by_itself() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let app = App::new(options(dir.path(), Network::Devnet), launcher.clone()).unwrap();
        app.apply_dna_mode();
        for _ in 0..3 {
            app.round();
        }
        // Only the DNA was launched: not on start, not on any round.
        assert_eq!(launcher.count(), 1);
        assert!(!app.miner.is_running());
        assert!(!app.settings.lock().mining.resume);
        // Even with "was running" left over from a crash, without the
        // owner's explicit choice nothing starts.
        app.settings.lock().mining.was_running = true;
        app.resume_done.store(false, Ordering::SeqCst);
        app.chain.lock().stage = Stage::Ready;
        app.maybe_resume_mining();
        assert_eq!(launcher.count(), 1);
        assert!(!app.miner.is_running());
    }

    #[test]
    fn mining_resumes_only_when_the_owner_asked_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let app = App::new(options(dir.path(), Network::Devnet), launcher.clone()).unwrap();
        {
            let mut s = app.settings.lock();
            s.mining.resume = true;
            s.mining.was_running = true;
            s.mining.backend = "cpu".into();
        }
        // No wallet has ever been unlocked: there is no address to pay.
        app.chain.lock().stage = Stage::Ready;
        app.maybe_resume_mining();
        assert!(!app.miner.is_running());
    }

    #[test]
    fn quitting_ends_every_child_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let app = App::new(options(dir.path(), Network::Devnet), launcher.clone()).unwrap();
        app.apply_dna_mode();
        app.start_miner(
            "dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk",
            "cpu",
            50,
            2,
        )
        .unwrap();
        assert_eq!(launcher.count(), 2);
        assert!(app.settings.lock().mining.was_running);
        app.shutdown();
        let l = launcher.launched.lock();
        for child in l.iter() {
            let s = child.state.lock();
            assert_eq!(s.lines, ["stop"], "asked to stop on its standard input");
            assert_eq!(s.exit, Some(0));
            assert!(!s.killed);
        }
        assert!(app.quitting.load(Ordering::SeqCst));
        // The miner was given the address file and nothing else of the wallet.
        let miner_args = l[1].args.join(" ");
        assert!(miner_args.contains("--address-file"));
        assert!(miner_args.contains("--node http://127.0.0.1:42781"));
    }

    #[test]
    fn the_wallet_looks_on_the_schedule_the_person_chose() {
        use qubiqoin_update::schedule::{CHECK_INTERVAL, STARTUP_DELAY};
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Devnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        {
            let s = app.update_schedule.lock();
            assert_eq!(
                s.interval(),
                Some(CHECK_INTERVAL),
                "on by default, 15 minutes"
            );
            let next = s.next().unwrap();
            assert!(
                next <= Instant::now() + STARTUP_DELAY,
                "the first look is at start"
            );
        }
        app.settings.lock().update_check_minutes = 60;
        app.update_step();
        assert_eq!(
            app.update_schedule.lock().interval(),
            Some(Duration::from_secs(3600))
        );
        app.settings.lock().update_check_minutes = 0;
        app.update_step();
        assert_eq!(app.update_schedule.lock().next(), None, "turned off");
    }

    #[test]
    fn nothing_is_installed_without_a_verified_file_or_with_automatic_updates_off() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Devnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let before = app.update.lock().clone();
        app.pretend_idle_for(Duration::from_secs(3600));
        let never = |_: &App| -> Result<String, crate::install::Refusal> {
            panic!("an installation was started without a verified file")
        };
        assert!(app.maybe_install_update(Ok(()), &never).is_none());
        app.settings.lock().auto_update = false;
        assert!(app.maybe_install_update(Ok(()), &never).is_none());
        assert_eq!(*app.update.lock(), before);
        assert!(!app.updating.load(Ordering::SeqCst));
    }

    // Obviously fake: exists only in tests.
    const PW: &str = "test-only-not-a-real-password-1";

    /// A wallet file in the app's list, opened, as the unlock request has it.
    fn new_wallet(app: &App, name: &str) -> (String, Wallet) {
        let phrase = qubiqoin_wallet_core::RecoveryPhrase::generate().unwrap();
        let (entry, wallet) = app
            .vault
            .lock()
            .add(app.network, name, &phrase, PW, 0, true)
            .unwrap();
        (entry.id, wallet)
    }

    fn reopen(app: &App, id: &str) -> Wallet {
        let path = app.vault.lock().path_of(id).unwrap();
        Wallet::open(&path, PW, None).unwrap()
    }

    #[test]
    fn several_wallets_are_unlocked_at_once_and_one_is_active() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Devnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let (a, wa) = new_wallet(&app, "A");
        let (b, wb) = new_wallet(&app, "B");
        let (c, wc) = new_wallet(&app, "C");
        drop(wc);
        app.open_wallet(&a, wa).unwrap();
        app.open_wallet(&b, wb).unwrap();
        assert_eq!(app.active_id().as_deref(), Some(b.as_str()));
        assert_eq!(app.unlocked_ids(), [b.clone(), a.clone()]);
        assert!(!app.is_unlocked(&c));
        assert_eq!(app.vault.lock().active().unwrap().id, b);
        // Each unlocked wallet has its own copy for the page.
        assert_eq!(app.snapshot_by_id(&a).unwrap()["name"], "A");
        assert_eq!(app.snapshot_by_id(&b).unwrap()["name"], "B");
        assert!(app.snapshot_by_id(&c).is_none());

        // One click: A takes B's place; B stays unlocked.
        app.activate(&a).unwrap();
        assert_eq!(app.active_id().as_deref(), Some(a.as_str()));
        assert_eq!(app.unlocked_ids(), [a.clone(), b.clone()]);
        assert_eq!(app.snapshot.lock().as_ref().unwrap()["name"], "A");
        app.activate(&a).unwrap();
        assert_eq!(app.unlocked_ids(), [a.clone(), b.clone()], "no change");

        // Choosing the locked C keeps A and B unlocked and asks for C's
        // password: nothing is active until then.
        app.activate(&c).unwrap();
        assert_eq!(app.active_id(), None);
        assert_eq!(app.vault.lock().active().unwrap().id, c);
        let mut open = app.unlocked_ids();
        open.sort();
        let mut want = vec![a.clone(), b.clone()];
        want.sort();
        assert_eq!(open, want);
        app.open_wallet(&c, reopen(&app, &c)).unwrap();
        assert_eq!(app.unlocked_ids().len(), 3);

        // Locking one never touches another.
        assert!(app.lock_one(&b, "by hand"));
        assert!(!app.is_unlocked(&b));
        assert!(app.is_unlocked(&a) && app.is_unlocked(&c));
        assert!(!app.lock_one(&b, "by hand"), "locked already");
        assert!(app.lock_wallet("by hand"));
        assert_eq!(app.active_id(), None);
        assert!(app.is_unlocked(&a), "the active one locked alone");
        assert_eq!(app.lock_all("quit"), 1);
        assert!(app.unlocked_ids().is_empty());
        assert!(app.parked.lock().is_empty());
        assert!(app.activate("0011223344556677").is_err());
    }

    #[test]
    fn each_wallet_locks_on_its_own_timer_and_never_means_never() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Devnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let (a, wa) = new_wallet(&app, "A");
        let (b, wb) = new_wallet(&app, "B");
        app.open_wallet(&a, wa).unwrap();
        app.open_wallet(&b, wb).unwrap();
        app.settings.lock().auto_lock_minutes = 5;
        assert_eq!(app.locks_in_of(&b), Some(300));
        assert!(app.locks_in_of(&a).is_some_and(|s| s > 290));
        // A has not been the active wallet for 6 minutes; B was used now.
        app.pretend_parked_for(&a, Duration::from_secs(6 * 60));
        assert_eq!(app.locks_in_of(&a), Some(0));
        app.round();
        assert!(!app.is_unlocked(&a), "A locked on its own timer");
        assert_eq!(app.active_id().as_deref(), Some(b.as_str()), "B did not");
        // With "never", nothing locks however long it stays unused.
        app.open_wallet(&a, reopen(&app, &a)).unwrap();
        app.settings.lock().auto_lock_minutes = settings::AUTO_LOCK_NEVER;
        app.pretend_parked_for(&b, Duration::from_secs(48 * 3600));
        app.pretend_idle_for(Duration::from_secs(48 * 3600));
        assert_eq!(app.locks_in(), None);
        app.round();
        assert_eq!(app.unlocked_ids().len(), 2);
        // And the active one locks by itself, alone, when its time is up.
        app.settings.lock().auto_lock_minutes = 1;
        app.pretend_parked_for(&b, Duration::from_secs(10));
        app.round();
        assert_eq!(app.active_id(), None);
        assert!(app.is_unlocked(&b));
    }

    #[test]
    fn a_wallet_of_another_network_or_with_other_keys_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Devnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let (a, wa) = new_wallet(&app, "A");
        let mainnet = Wallet::create(
            Network::Mainnet,
            &qubiqoin_wallet_core::RecoveryPhrase::generate().unwrap(),
            "",
            qubiqoin_wallet_core::WalletOptions::default(),
        )
        .unwrap();
        let e = app.open_wallet(&a, mainnet).unwrap_err();
        assert!(e.contains("different networks"), "{e}");
        let (_, other) = new_wallet(&app, "B");
        let e = app.open_wallet(&a, other).unwrap_err();
        assert!(e.contains("another wallet"), "{e}");
        assert!(app.unlocked_ids().is_empty());
        app.open_wallet(&a, wa).unwrap();
        assert_eq!(app.unlocked_ids(), [a]);
    }

    #[test]
    fn at_most_so_many_wallets_are_unlocked_and_a_busy_one_holds_back_an_update() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Devnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let mut ids = Vec::new();
        for i in 0..=MAX_UNLOCKED {
            let (id, w) = new_wallet(&app, &format!("W{i}"));
            let opened = app.open_wallet(&id, w);
            if i < MAX_UNLOCKED {
                opened.unwrap();
            } else {
                assert!(opened.unwrap_err().contains("Lock one first"));
            }
            ids.push(id);
        }
        assert_eq!(app.unlocked_ids().len(), MAX_UNLOCKED);
        assert!(!app.parked_busy());
        let p = app.parked.lock().get(&ids[0]).cloned().unwrap();
        let held = p.session.lock();
        assert!(app.parked_busy(), "a wallet in use is no safe moment");
        drop(held);
        assert!(!app.parked_busy());
        // Installing an update locks every one of them.
        app.stop_for_install();
        assert!(app.unlocked_ids().is_empty());
    }

    #[test]
    fn balances_of_a_wallet_are_split_into_confirmed_and_pending() {
        let snap =
            json!({"balance": {"available": 5, "immature": 2, "unconfirmed": 3, "total": 10}});
        assert_eq!(
            balance_of(&snap),
            json!({"confirmed": 7, "pending": 3, "available": 5, "total": 10})
        );
        assert_eq!(balance_of(&Value::Null)["total"], 0);
        let shared = json!({"balance": {"unconfirmed": 1, "unconfirmed_untrusted": 2, "total": 4}});
        assert_eq!(balance_of(&shared)["pending"], 3);
        assert_eq!(balance_of(&shared)["confirmed"], 1);
    }

    #[test]
    fn folder_sizes_are_summed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/one"), [0u8; 100]).unwrap();
        std::fs::write(dir.path().join("a/b/two"), [0u8; 23]).unwrap();
        assert_eq!(dir_size(dir.path()), Some(123));
        assert_eq!(dir_size(&dir.path().join("missing")), None);
    }
}
