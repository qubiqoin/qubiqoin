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

/// The unlocked wallet.
pub struct Session {
    pub id: String,
    pub wallet: Wallet,
    /// Confirmed transactions a reorganisation took out of the chain,
    /// remembered until the wallet is locked.
    pub reorged: BTreeMap<String, ReorgNote>,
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
    pub origin: Mutex<String>,
    pub settings: Mutex<Settings>,
    pub vault: Mutex<Vault>,
    pub session: Mutex<Option<Session>>,
    /// The page's copy of the open wallet, replaced after every sync, so a
    /// request never waits for a wallet that is busy signing.
    pub snapshot: Mutex<Option<Value>>,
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
        let loaded = settings::load(&dir);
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
        }
    }

    /// Starts or stops the wallet's own DNA as the settings say. Full DNA is
    /// the default; Light DNA runs no DNA. Wallet data is never touched.
    pub fn apply_dna_mode(&self) {
        if !self.launched {
            return;
        }
        let mode = self.settings.lock().dna_mode;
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
        if !self.launched || self.settings.lock().dna_mode != DnaMode::Full {
            return;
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
            // again by its source: a new one starts from the genesis block.
            && !s.dropped()
        {
            return Ok(s.clone());
        }
        let made = match mode {
            DnaMode::Full => NodeSource::local(&url, self.network),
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

    /// Seconds until the wallet locks itself, while it is unlocked.
    pub fn locks_in(&self) -> Option<u64> {
        if self.snapshot.lock().is_none() {
            return None;
        }
        let limit = u64::from(self.settings.lock().auto_lock_minutes) * 60;
        Some(limit.saturating_sub(self.idle().as_secs()))
    }

    /// Whether a wallet that has been idle this long must lock.
    pub fn should_lock(idle: Duration, auto_lock_minutes: u32, signing: bool) -> bool {
        !signing && idle >= Duration::from_secs(u64::from(auto_lock_minutes) * 60)
    }

    /// Saves and forgets the open wallet: its keys leave this process's
    /// memory (wallet-core wipes them when the wallet is dropped). The miner
    /// keeps running: it only ever had the payout address.
    pub fn lock_wallet(&self, why: &str) -> bool {
        // A wallet that is signing is not interrupted: the caller is told.
        let Some(mut guard) = self.session.try_lock_for(Duration::from_secs(3)) else {
            return false;
        };
        let Some(session) = guard.take() else {
            return false;
        };
        drop(guard);
        if let Err(e) = session.wallet.save() {
            self.log.line("wallet_save_failed", &[("why", &e)]);
        }
        let id = session.id.clone();
        drop(session);
        *self.snapshot.lock() = None;
        *self.plan.lock() = None;
        self.signing.reset();
        self.log
            .line("wallet_locked", &[("wallet", &id), ("why", &why)]);
        true
    }

    /// Makes `wallet` the open one.
    pub fn open_session(&self, id: &str, wallet: Wallet) {
        let mut session = Session {
            id: id.to_string(),
            wallet,
            reorged: BTreeMap::new(),
        };
        self.remember_mining_address(&mut session);
        // Always one receiving address that nobody has paid yet.
        let has_fresh = session.wallet.addresses().iter().any(|a| {
            a.path.purpose == qubiqoin_wallet_core::keys::Purpose::Receive && a.issued && !a.used
        });
        if !has_fresh && session.wallet.new_address(None).is_ok() {
            let _ = session.wallet.save();
        }
        *self.snapshot.lock() = Some(self.snapshot_of(&session));
        *self.session.lock() = Some(session);
        *self.plan.lock() = None;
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
                        view.stage = if view.info.is_null() {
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

    fn sync_wallet(&self, session: &mut Session, source: &NodeSource) {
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
                *self.sync_error.lock() = None;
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
                let mut changed = session.wallet.next_height() != next_before
                    || session.wallet.pending().len() != pending_before
                    || report.outputs_found > 0
                    || report.outputs_spent > 0;
                // Always one receiving address that nobody has paid yet.
                let has_fresh = session.wallet.addresses().iter().any(|a| {
                    a.path.purpose == qubiqoin_wallet_core::keys::Purpose::Receive
                        && a.issued
                        && !a.used
                });
                if !has_fresh && session.wallet.new_address(None).is_ok() {
                    changed = true;
                }
                changed |= crate::qidjobs::step(self, session, source);
                if changed && let Err(e) = session.wallet.save() {
                    *self.sync_error.lock() =
                        Some(format!("The wallet file could not be written: {e}"));
                }
            }
            Err(e) => {
                *self.sync_error.lock() = Some(clean_text(&e.to_string(), 300));
            }
        }
        *self.snapshot.lock() = Some(self.snapshot_of(session));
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
        let n = self.rounds.fetch_add(1, Ordering::SeqCst);
        if !self.launched {
            return;
        }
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
                self.sync_wallet(session, source);
            }
            self.look_at_miner_account(source);
            self.maybe_resume_mining();
        }
        let minutes = self.settings.lock().auto_lock_minutes;
        if self.snapshot.lock().is_some()
            && Self::should_lock(self.idle(), minutes, self.signing.is_active())
        {
            self.lock_wallet("idle");
        }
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
        self.lock_wallet("quit");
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
        let moment = Moment {
            signing: self.signing.is_active(),
            plan_waiting: self.plan.lock().is_some(),
            wallet_busy: guard.is_none(),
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
        self.lock_wallet("update");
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
mod tests {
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
    fn nothing_runs_on_a_network_that_has_not_launched() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let app = App::new(options(dir.path(), Network::Mainnet), launcher.clone()).unwrap();
        assert!(!app.launched);
        app.apply_dna_mode();
        app.round();
        app.round();
        assert_eq!(launcher.count(), 0, "no DNA and no miner for mainnet");
        assert!(app.source().is_err());
        assert_eq!(app.chain.lock().stage, Stage::Off);
        assert!(app.snapshot.lock().is_none());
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
