//! The wallet: keys, addresses, persistence, balances and the signing
//! engine. Scanning is in [`crate::scan`], building transactions in
//! [`crate::send`], contracts in [`crate::contracts`], Q-ID in
//! [`crate::qid`].

use crate::chain::{ChainSource, SourceError};
use crate::error::{Result, WalletError, invalid, refused};
use crate::file::{self, FileKey, WALLET_MAGIC};
use crate::keys::{KeyPath, MasterSeed, Purpose, RecoveryPhrase};
use crate::psqt::Psqt;
use crate::state::{
    Contact, DEFAULT_GAP_LIMIT, KeyEntry, OwnedOutput, Owner, PendingStatus, PendingTx,
    PsqtSession, STATE_SCHEMA, ScanState, Secrets, Settings, WalletState, WatchEntry,
    decode_plaintext, encode_plaintext,
};
use crate::transfer::base64_decode;
use qubiqoin_core::address::Address;
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::consensus::{StateView, TxContext, Utxo, median_time_past};
use qubiqoin_core::names::{NameRecord, name_fee};
use qubiqoin_core::policy::Policy;
use qubiqoin_core::reward::{Account, RewardView};
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::{ChainParams, CoreError, Hash32, Network};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_crypto::pqdual::{AuthSignatures, KeyBundle};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Choices made when a wallet is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalletOptions {
    pub account: u32,
    /// The first height to scan. Zero scans the whole chain; a new wallet
    /// uses the current height.
    pub birthday: u64,
    /// Address gap limit of the receive and change chains.
    pub gap_limit: u32,
}

impl Default for WalletOptions {
    fn default() -> Self {
        Self {
            account: 0,
            birthday: 0,
            gap_limit: DEFAULT_GAP_LIMIT,
        }
    }
}

/// The balance of a wallet, in qubit, as of its last scanned block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Balance {
    /// Confirmed, mature, spendable now.
    pub available: u64,
    /// Reward payouts that have not reached their maturity.
    pub immature: u64,
    /// The change of the wallet's own transactions that are not in a block
    /// yet (and payments to itself): outputs of unconfirmed transactions
    /// whose every input was a coin of this wallet or such change. Counted
    /// once: change that a later unconfirmed transaction of the wallet
    /// spends is not counted again. Pending parents may have left the pool,
    /// reached the relay depth limit or be reserved. Use
    /// [`Wallet::spendable_balance`] for payment planning.
    pub unconfirmed: u64,
    /// Outputs to this wallet in its unconfirmed transactions that others
    /// funded in part (a PSQT signed together): not spendable before a
    /// block holds them.
    pub unconfirmed_untrusted: u64,
    /// Held under contract policies (multisig, time locks, inheritance,
    /// escrow, hash time locks), whoever can spend them now.
    pub locked_in_contracts: u64,
    /// Held by Q-ID name records and name pre-commitments.
    pub names: u64,
    /// On commitments the wallet watches without holding a key.
    pub watched: u64,
}

impl Balance {
    /// Everything the wallet's keys control or will control, without the
    /// watched commitments.
    pub fn total(&self) -> u64 {
        self.available
            .saturating_add(self.immature)
            .saturating_add(self.unconfirmed)
            .saturating_add(self.unconfirmed_untrusted)
            .saturating_add(self.locked_in_contracts)
            .saturating_add(self.names)
    }

    /// Confirmed coins plus all locally funded unconfirmed change, even
    /// when it cannot be spent yet. For a payment use
    /// [`Wallet::spendable_balance`] instead.
    pub fn spendable_with_change(&self) -> u64 {
        self.available.saturating_add(self.unconfirmed)
    }
}

/// The longest chain of unconfirmed transactions the nodes relay, the
/// newest included (`MAX_CHAIN_DEPTH` of the node's pool). Change of a
/// transaction at this depth is not offered until a block holds an
/// ancestor.
pub const MAX_UNCONFIRMED_CHAIN: usize = 8;

/// An output of one of the wallet's own unconfirmed transactions that comes
/// back to one of its keys, where every input of that transaction (and of
/// its unconfirmed ancestors) was the wallet's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnconfirmedCoin {
    /// The output as a coin. Its height is the one after the wallet's view
    /// when the transaction was made; it is not in a block.
    pub coin: OwnedOutput,
    /// Unconfirmed transactions in the chain that ends with the one that
    /// made it (1: its transaction spends confirmed coins only).
    pub depth: usize,
}

/// What one address of the wallet holds (see [`Wallet::address_balances`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressBalance {
    /// In blocks, not spent by an unconfirmed transaction of the wallet;
    /// immature rewards included.
    pub confirmed: u64,
    /// In unconfirmed transactions of the wallet, not spent by another.
    pub unconfirmed: u64,
}

/// Where an unconfirmed transaction of the wallet stands among the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingNode {
    /// 1 plus the depth of its deepest unconfirmed parent of the wallet.
    pub depth: usize,
    /// Every input is a coin of the wallet's keys, confirmed or change of
    /// another trusted transaction of the wallet.
    pub trusted: bool,
    /// Competes with another live branch, or descends from one. Neither
    /// branch can be counted as a balance until the conflict is resolved.
    ambiguous: bool,
}

/// Something the user should know about the state of the wallet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletWarning {
    /// A watch-only wallet has few unused keys left of the range it was
    /// given. Import a larger range before it runs out: outputs to keys
    /// beyond the range would not be seen.
    WatchRangeLow { purpose: Purpose, remaining: u32 },
    /// The wallet file is protected with test-strength password hashing.
    WeakFileProtection,
    /// A contract has no confirmed descriptor backup.
    ContractNotBackedUp { commitment: Hash32 },
}

/// One of the wallet's addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressInfo {
    pub address: String,
    pub path: KeyPath,
    pub label: Option<String>,
    pub used: bool,
    pub issued: bool,
}

/// A list of key ids for a watch-only wallet. There is no public key
/// derivation: every key of the range is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchOnlyExport {
    pub network: Network,
    pub account: u32,
    pub wallet_id: Hash32,
    /// `(path, key id)`, ascending by path.
    pub keys: Vec<(KeyPath, Hash32)>,
}

/// The most keys one call derives beyond the cache.
const MAX_KEYS_PER_CALL: usize = 1_000_000;

const WATCH_MAGIC: &[u8; 4] = b"qbqw";
const WATCH_VERSION: u8 = 1;
const MAX_WATCH_KEYS: usize = 1_000_000;

impl WatchOnlyExport {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(48 + 41 * self.keys.len());
        w.raw(WATCH_MAGIC)
            .u8(WATCH_VERSION)
            .u8(self.network.id())
            .u32(self.account)
            .raw(&self.wallet_id)
            .u32(self.keys.len() as u32);
        for (path, key_id) in &self.keys {
            crate::state::write_path(&mut w, path);
            w.raw(key_id);
        }
        w.0
    }

    /// Strict decoding: one encoding per list, paths strictly ascending
    /// and all of the stated account.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let bad = |_| WalletError::Invalid("watch-only list: truncated".into());
        let mut r = Reader::new(bytes);
        if r.take(4).map_err(bad)? != WATCH_MAGIC || r.u8().map_err(bad)? != WATCH_VERSION {
            return invalid("watch-only list: not a list of this version");
        }
        let Some(network) = Network::from_id(r.u8().map_err(bad)?) else {
            return invalid("watch-only list: unknown network");
        };
        let account = r.u32().map_err(bad)?;
        let wallet_id: Hash32 = r.array().map_err(bad)?;
        let n = r.u32().map_err(bad)? as usize;
        if n > MAX_WATCH_KEYS || r.remaining() / 41 < n {
            return invalid("watch-only list: truncated");
        }
        let mut keys: Vec<(KeyPath, Hash32)> = Vec::with_capacity(n);
        for _ in 0..n {
            let path = crate::state::read_path(&mut r)
                .map_err(|m| WalletError::Invalid(format!("watch-only list: {m}")))?;
            let key_id: Hash32 = r.array().map_err(bad)?;
            if path.account != account || keys.last().is_some_and(|(p, _)| *p >= path) {
                return invalid("watch-only list: paths out of order");
            }
            keys.push((path, key_id));
        }
        if r.finish().is_err() {
            return invalid("watch-only list: trailing bytes");
        }
        Ok(Self {
            network,
            account,
            wallet_id,
            keys,
        })
    }
}

/// How [`Wallet::sign_psqt`] runs.
#[derive(Clone, Copy, Default)]
pub struct SignOptions<'a> {
    /// Called after every finished signature with `(done, total)`. It is
    /// called from the signing threads.
    pub progress: Option<&'a (dyn Fn(usize, usize) + Sync)>,
    /// Signing stops starting new signatures once this is set.
    pub cancel: Option<&'a AtomicBool>,
    /// How many signatures are started at once (all of them when `None`).
    /// The cancel flag is looked at between batches.
    pub batch: Option<usize>,
    /// Allow signature hash flags other than ALL when the PSQT asks for
    /// them. Such a signature lets others change parts of the transaction,
    /// so only protocols that need it (the atomic name sale) set this.
    pub allow_non_all: bool,
    /// Used to check the spent outputs of inputs that are not the wallet's
    /// own against the chain.
    pub source: Option<&'a dyn ChainSource>,
    /// Sign these inputs only (all inputs when `None`).
    pub only_inputs: Option<&'a [usize]>,
}

/// What a PSQT means for this wallet: what a user must see before the
/// wallet signs something it did not build itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsqtReview {
    /// Destinations, amounts, fee, locks and signatures (see
    /// [`Psqt::inspect`]).
    pub summary: crate::psqt::PsqtSummary,
    /// Inputs that spend outputs this wallet knows (its coins, names and
    /// contract outputs).
    pub own_inputs: Vec<usize>,
    /// Inputs for which this wallet holds a key that is still needed:
    /// what `sign_psqt` would sign.
    pub signable_inputs: Vec<usize>,
    /// Inputs whose spent output is shown differently from the wallet's
    /// own record of it. The wallet refuses to sign such a PSQT.
    pub mismatched_inputs: Vec<usize>,
    /// Outputs that pay an address of one of this wallet's keys (verified:
    /// from its key cache, or by deriving the key a hint names).
    pub own_outputs: Vec<usize>,
    /// Value of the wallet's own single-owner outputs the transaction
    /// spends.
    pub spent_from_wallet: u64,
    /// Value of `own_outputs`.
    pub paid_to_wallet: u64,
}

impl PsqtReview {
    /// What the wallet's own coins lose if the transaction is confirmed
    /// (zero if it gains).
    pub fn net_cost(&self) -> u64 {
        self.spent_from_wallet.saturating_sub(self.paid_to_wallet)
    }
}

/// What [`Wallet::sign_psqt`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignReport {
    /// Authorizations added by this call.
    pub signed: usize,
    /// Inputs whose spent output could be compared neither with the
    /// wallet's records nor with the chain. The signatures are still safe:
    /// they commit to the outputs as shown, and are invalid if those were
    /// not the real ones.
    pub unverified_inputs: Vec<usize>,
    /// `(input, key index)` of entries that carried two signatures which
    /// did not verify, in the place of a key of this wallet. The wallet
    /// signed and replaced them.
    pub invalid_replaced: Vec<(usize, u8)>,
}

/// What became of a transaction that was handed to the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submission {
    /// The source said it took the transaction.
    Accepted,
    /// The source did not say whether it took the transaction (no answer,
    /// a broken connection, an error that is not a refusal). It may have
    /// it. The text says what happened.
    Unknown(String),
}

/// The result of [`Wallet::broadcast_tracked`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broadcast {
    pub txid: Hash32,
    pub submission: Submission,
}

/// What [`Wallet::commit`] changed, for [`Wallet::uncommit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    pub txid: Hash32,
    /// The unconfirmed transactions that were marked as replaced.
    replaced: Vec<Hash32>,
    /// Addresses that were not in the list of paid addresses before.
    newly_paid: Vec<String>,
}

/// A fully authorized transaction that passed the consensus checks of
/// `qubiqoin-core` against the wallet's view, signatures included. It can
/// only be made by [`Wallet::finalize_psqt`], and only it can be broadcast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedTx {
    tx: Transaction,
    txid: Hash32,
    fee: u64,
    size: usize,
}

impl VerifiedTx {
    pub fn tx(&self) -> &Transaction {
        &self.tx
    }
    pub fn txid(&self) -> Hash32 {
        self.txid
    }
    /// The whole fee, a consensus name fee included.
    pub fn fee(&self) -> u64 {
        self.fee
    }
    pub fn size(&self) -> usize {
        self.size
    }
}

pub struct Wallet {
    pub(crate) state: WalletState,
    pub(crate) secrets: Secrets,
    pub(crate) master: Option<MasterSeed>,
    pub(crate) file: Option<(PathBuf, FileKey)>,
    pub(crate) params: ChainParams,
    pub(crate) domain: Hash32,
    pub(crate) genesis: Hash32,
    /// Commitment to owner, for everything the wallet looks for.
    pub(crate) owners: HashMap<Hash32, Owner>,
    /// Key id to path, for every cached key.
    pub(crate) key_ids: HashMap<Hash32, KeyPath>,
    /// The keys of `owners` as a list: what every block's filter is asked
    /// for.
    pub(crate) watched: Vec<Hash32>,
    /// Whether new transactions may spend the wallet's own unconfirmed
    /// change. Not stored in the file; off until the program says so.
    pub(crate) spend_unconfirmed_change: bool,
    /// Additional client-side evidence about unconfirmed outputs. Never
    /// persist the current view of a node's transaction pool.
    unconfirmed_change_allowlist: Option<BTreeSet<OutPoint>>,
    /// The smallest PAY output the wallet's node says it relays (zero: it
    /// did not say). Not stored in the file.
    pub(crate) node_dust_threshold: u64,
}

impl core::fmt::Debug for Wallet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Wallet")
            .field("network", &self.state.network)
            .field("wallet_id", &hex::encode(self.state.wallet_id))
            .field("watch_only", &self.state.watch_only)
            .field("locked", &self.is_locked())
            .field("keys", &self.state.keys.len())
            .field("outputs", &self.state.outputs.len())
            .field("next_height", &self.state.scan.next_height)
            .field("secrets", &self.secrets)
            .finish()
    }
}

/// The entry of the key at `path`, with its public key bundle.
pub(crate) fn derive_entry(
    master: &MasterSeed,
    network: Network,
    path: KeyPath,
) -> Result<KeyEntry> {
    let bundle = master.secret_bundle(network, &path).public();
    let key_id = bundle.key_id();
    Ok(KeyEntry {
        path,
        key_id,
        commitment: Policy::single(key_id)?.commitment(),
        bundle: bundle.to_bytes().to_vec(),
        used: false,
        issued: false,
    })
}

fn new_state(
    network: Network,
    opts: &WalletOptions,
    wallet_id: Hash32,
    watch_only: bool,
) -> WalletState {
    WalletState {
        schema: STATE_SCHEMA,
        network,
        account: opts.account,
        wallet_id,
        uses_passphrase: false,
        watch_only,
        birthday: opts.birthday,
        keys: Vec::new(),
        labels: BTreeMap::new(),
        address_book: Vec::new(),
        outputs: BTreeMap::new(),
        history: Vec::new(),
        name_commits: Vec::new(),
        pending: Vec::new(),
        contracts: Vec::new(),
        watch: Vec::new(),
        psqt_sessions: Vec::new(),
        settings: Settings {
            gap_limit: opts.gap_limit.max(1),
            ..Settings::default()
        },
        scan: ScanState {
            next_height: opts.birthday,
            recent: Vec::new(),
            genesis_checked: false,
            first_scan_done: false,
            first_scan_keys: 0,
        },
        paid_addresses: BTreeSet::new(),
        paid_names: BTreeSet::new(),
    }
}

impl Wallet {
    fn assemble(
        state: WalletState,
        secrets: Secrets,
        master: Option<MasterSeed>,
        file: Option<(PathBuf, FileKey)>,
    ) -> Result<Self> {
        let params = state.network.params();
        if !params.is_launched() {
            return refused(
                "this network has no genesis block yet; a wallet for it would hold keys of a chain that does not exist",
            );
        }
        let mut w = Self {
            domain: params.domain(),
            genesis: params.genesis_hash(),
            params,
            state,
            secrets,
            master,
            file,
            owners: HashMap::new(),
            key_ids: HashMap::new(),
            watched: Vec::new(),
            spend_unconfirmed_change: false,
            unconfirmed_change_allowlist: None,
            node_dust_threshold: 0,
        };
        w.rebuild_index();
        Ok(w)
    }

    /// Lets new transactions spend the change of the wallet's own
    /// unconfirmed transactions, as Bitcoin Core does: change of a
    /// transaction whose every input was the wallet's own (recursively),
    /// never an unconfirmed payment from someone else, and never at the
    /// end of a chain as long as the nodes relay
    /// ([`MAX_UNCONFIRMED_CHAIN`]). Off by default (the wallet daemon of
    /// an exchange keeps it off); not stored in the wallet file.
    pub fn set_spend_unconfirmed_change(&mut self, on: bool) {
        self.spend_unconfirmed_change = on;
    }

    pub fn spends_unconfirmed_change(&self) -> bool {
        self.spend_unconfirmed_change
    }

    /// Narrow the pending change available to new payments to outputs
    /// whose parents the client has checked. An empty set blocks all
    /// pending change, including newly submitted transactions until the
    /// client observes them. `None` removes this extra filter. Neither
    /// setting enables change spending or grants trust to an external coin.
    ///
    /// Clients using this policy should start with an empty set, refresh
    /// after syncing and before use, and install an empty set on failure.
    /// Existing transaction verification and rebroadcast are unaffected.
    pub fn set_unconfirmed_change_allowlist(&mut self, allowed: Option<BTreeSet<OutPoint>>) {
        self.unconfirmed_change_allowlist = allowed;
    }

    /// The current in-memory filter, before wallet ownership and depth checks.
    pub fn unconfirmed_change_allowlist(&self) -> Option<&BTreeSet<OutPoint>> {
        self.unconfirmed_change_allowlist.as_ref()
    }

    /// After rollback an old output may become pending again, without its
    /// parent returning to the client's node. Keep the filter enabled.
    pub(crate) fn clear_change_evidence(&mut self) {
        if let Some(allowed) = &mut self.unconfirmed_change_allowlist {
            allowed.clear();
        }
    }

    /// The smallest payment output the wallet's node says it relays (the
    /// `dust_threshold` of its fee answer). Plans never make an output
    /// below the larger of this, [`crate::send::RELAY_DUST_THRESHOLD`] and
    /// the cost of spending an input at the fee rate. Zero forgets it. Not
    /// stored in the wallet file.
    pub fn set_node_dust_threshold(&mut self, qubit: u64) {
        self.node_dust_threshold = qubit;
    }

    /// The smallest PAY output a plan at `rate` makes: see
    /// [`Wallet::set_node_dust_threshold`].
    pub fn dust_threshold(&self, rate: u64) -> u64 {
        crate::send::dust_threshold(rate).max(self.node_dust_threshold)
    }

    /// A new wallet for `phrase` (and `passphrase`, which may be empty) on
    /// `network`. It exists in memory only until [`Wallet::save_as`].
    ///
    /// The first keys of every chain are generated here (about 150 ms each,
    /// in parallel).
    pub fn create(
        network: Network,
        phrase: &RecoveryPhrase,
        passphrase: &str,
        opts: WalletOptions,
    ) -> Result<Self> {
        let master = phrase.master_seed(passphrase);
        let mut state = new_state(
            network,
            &opts,
            master.wallet_id(network, opts.account),
            false,
        );
        state.uses_passphrase = !passphrase.is_empty();
        let secrets = Secrets {
            entropy: Some(zeroize::Zeroizing::new(*phrase.entropy())),
            items: BTreeMap::new(),
        };
        let mut w = Self::assemble(state, secrets, Some(master), None)?;
        w.ensure_keys()?;
        w.state.scan.first_scan_keys = w.state.keys.len() as u64;
        Ok(w)
    }

    /// A wallet that sees and never signs, from an explicit list of keys.
    pub fn create_watch_only(export: &WatchOnlyExport, opts: WalletOptions) -> Result<Self> {
        let opts = WalletOptions {
            account: export.account,
            ..opts
        };
        let mut state = new_state(export.network, &opts, export.wallet_id, true);
        for (path, key_id) in &export.keys {
            state.keys.push(KeyEntry {
                path: *path,
                key_id: *key_id,
                commitment: Policy::single(*key_id)?.commitment(),
                bundle: Vec::new(),
                used: false,
                issued: false,
            });
        }
        state.keys.sort_by_key(|k| k.path);
        Self::assemble(state, Secrets::default(), None, None)
    }

    // ---- Identity ----

    pub fn network(&self) -> Network {
        self.state.network
    }
    pub fn params(&self) -> &ChainParams {
        &self.params
    }
    /// `DOMAIN` of the wallet's network.
    pub fn domain(&self) -> Hash32 {
        self.domain
    }
    pub fn wallet_id(&self) -> Hash32 {
        self.state.wallet_id
    }
    pub fn is_watch_only(&self) -> bool {
        self.state.watch_only
    }
    /// The wallet holds a phrase but its keys are not in memory.
    pub fn is_locked(&self) -> bool {
        !self.state.watch_only && self.master.is_none()
    }
    pub fn settings(&self) -> &Settings {
        &self.state.settings
    }
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.state.settings
    }
    /// The whole persistent state, for display.
    pub fn state(&self) -> &WalletState {
        &self.state
    }

    pub(crate) fn master(&self) -> Result<&MasterSeed> {
        if self.state.watch_only {
            return Err(WalletError::WatchOnly);
        }
        self.master.as_ref().ok_or(WalletError::Locked)
    }

    /// The recovery phrase, to show it to the user for a backup.
    pub fn recovery_phrase(&self) -> Result<RecoveryPhrase> {
        if self.state.watch_only {
            return Err(WalletError::WatchOnly);
        }
        self.secrets
            .entropy
            .as_ref()
            .map(|e| RecoveryPhrase::from_entropy(e))
            .ok_or(WalletError::Locked)
    }

    // ---- Keys ----

    pub(crate) fn rebuild_index(&mut self) {
        self.owners.clear();
        self.key_ids.clear();
        for w in &self.state.watch {
            self.owners.insert(w.commitment, Owner::Watch);
        }
        for c in &self.state.contracts {
            self.owners.insert(
                c.commitment,
                Owner::Contract {
                    commitment: c.commitment,
                },
            );
        }
        for k in &self.state.keys {
            self.owners.insert(k.commitment, Owner::Key(k.path));
            self.key_ids.insert(k.key_id, k.path);
        }
        self.watched = self.owners.keys().copied().collect();
    }

    /// Keys kept ready beyond the highest used index of a chain.
    fn lookahead(&self, purpose: Purpose) -> u32 {
        let gap = self.state.settings.gap_limit.max(1);
        match purpose {
            Purpose::Receive | Purpose::Change => gap,
            Purpose::Name => gap.min(5),
            Purpose::Mining => gap.min(2),
            Purpose::Swap | Purpose::Identity => 0,
        }
    }

    pub(crate) fn count(&self, purpose: Purpose) -> u32 {
        self.state
            .keys
            .iter()
            .filter(|k| k.path.purpose == purpose)
            .count() as u32
    }

    /// Derives the keys that are missing below the look-ahead of every
    /// chain. Returns whether any was added. Does nothing in a locked or
    /// watch-only wallet.
    pub(crate) fn ensure_keys(&mut self) -> Result<bool> {
        let Some(master) = self.master.clone() else {
            return Ok(false);
        };
        let mut missing = Vec::new();
        for purpose in Purpose::ALL {
            let highest_used = self
                .state
                .keys
                .iter()
                .filter(|k| k.path.purpose == purpose && k.used)
                .map(|k| k.path.index + 1)
                .max()
                .unwrap_or(0);
            let want = highest_used.saturating_add(self.lookahead(purpose));
            for index in self.count(purpose)..want {
                missing.push(KeyPath::new(self.state.account, purpose, index));
            }
        }
        if missing.is_empty() {
            return Ok(false);
        }
        let network = self.state.network;
        let derived: Vec<KeyEntry> = missing
            .par_iter()
            .map(|p| derive_entry(&master, network, *p))
            .collect::<Result<_>>()?;
        self.cache_keys(derived);
        Ok(true)
    }

    /// Adds derived keys to the cache. The cache keeps what identifies a
    /// key, not its public key bundle (2,657 bytes that follow from the
    /// phrase).
    pub(crate) fn cache_keys(&mut self, derived: Vec<KeyEntry>) {
        self.state
            .keys
            .extend(derived.into_iter().map(|k| KeyEntry {
                bundle: Vec::new(),
                ..k
            }));
        self.state.keys.sort_by_key(|k| k.path);
        self.rebuild_index();
    }

    /// Makes sure the key at `path` is in the cache (deriving every index
    /// of its chain up to it) and returns its entry of the cache, which
    /// holds no public key bundle.
    pub(crate) fn key_at(&mut self, path: KeyPath) -> Result<KeyEntry> {
        if path.account != self.state.account {
            return invalid("the key path is for another account");
        }
        if let Some(k) = self.key_entry(&path) {
            return Ok(k.clone());
        }
        let master = self.master()?.clone();
        let network = self.state.network;
        let missing: Vec<KeyPath> = (self.count(path.purpose)..=path.index)
            .map(|i| KeyPath::new(path.account, path.purpose, i))
            .collect();
        if missing.len() > MAX_KEYS_PER_CALL {
            return invalid("the key index is unreasonably large");
        }
        let derived: Vec<KeyEntry> = missing
            .par_iter()
            .map(|p| derive_entry(&master, network, *p))
            .collect::<Result<_>>()?;
        self.cache_keys(derived);
        self.key_entry(&path)
            .cloned()
            .ok_or_else(|| WalletError::Invalid("key derivation failed".into()))
    }

    /// The public half of the key at `path`, with its public key bundle.
    /// The key is put into the cache if it is not there (with every key
    /// before it on its chain); the bundle is derived by this call (about
    /// 150 ms) and is empty in a watch-only wallet.
    pub fn key(&mut self, path: KeyPath) -> Result<KeyEntry> {
        let mut entry = self.key_at(path)?;
        entry.bundle = self.public_bundle(&path).unwrap_or_default();
        Ok(entry)
    }

    /// Where the key at `path` is in the cache, which is kept ascending by
    /// path (a wallet of an exchange holds hundreds of thousands of keys).
    fn key_position(&self, path: &KeyPath) -> Option<usize> {
        self.state.keys.binary_search_by_key(path, |k| k.path).ok()
    }

    pub(crate) fn key_entry(&self, path: &KeyPath) -> Option<&KeyEntry> {
        self.key_position(path).and_then(|i| self.state.keys.get(i))
    }

    fn mark(&mut self, path: &KeyPath, used: bool) {
        if let Some(k) = self
            .key_position(path)
            .and_then(|i| self.state.keys.get_mut(i))
        {
            k.issued = true;
            k.used |= used;
        }
    }

    pub(crate) fn mark_used(&mut self, path: &KeyPath) {
        self.mark(path, true);
    }

    pub(crate) fn mark_issued(&mut self, path: &KeyPath) {
        self.mark(path, false);
    }

    /// Records that the keys at `paths` were handed out (as addresses) by
    /// another copy of this wallet, so that this one does not hand them out
    /// again: a watch-only wallet learns it from its signing wallet, and
    /// the signing wallet from the program that hands out addresses for
    /// it. Paths that are not in the cache are skipped. Returns how many
    /// keys were newly marked.
    pub fn note_issued(&mut self, paths: &[KeyPath]) -> usize {
        let mut marked = 0;
        for path in paths {
            if let Some(k) = self
                .key_position(path)
                .and_then(|i| self.state.keys.get_mut(i))
                && !k.issued
            {
                k.issued = true;
                marked += 1;
            }
        }
        marked
    }

    /// The next key of a chain that was neither used nor handed out.
    ///
    /// A wallet restored from its phrase looks only `gap_limit` keys beyond
    /// the last one that received something, so no more than that many
    /// unused keys are ever handed out: the call fails instead.
    pub(crate) fn issue_next(&mut self, purpose: Purpose) -> Result<KeyEntry> {
        self.ensure_keys()?;
        let next = self
            .state
            .keys
            .iter_mut()
            .filter(|k| k.path.purpose == purpose && !k.used && !k.issued)
            .min_by_key(|k| k.path.index);
        match next {
            Some(k) => {
                k.issued = true;
                Ok(k.clone())
            }
            None if self.state.watch_only => refused(
                "every key of the imported range was handed out; import a larger range from the signing wallet",
            ),
            None if self.master.is_none() => Err(WalletError::Locked),
            None => refused(
                "too many addresses in a row have not received anything: a wallet restored from the recovery phrase would not look further than the gap limit",
            ),
        }
    }

    /// The key for the change of a transaction: a fresh one while there is
    /// one, else the latest (many unconfirmed transactions in a row).
    pub(crate) fn change_key(&mut self) -> Result<KeyEntry> {
        match self.issue_next(Purpose::Change) {
            Ok(k) => Ok(k),
            Err(WalletError::Refused(_)) => self
                .state
                .keys
                .iter()
                .filter(|k| k.path.purpose == Purpose::Change)
                .max_by_key(|k| k.path.index)
                .cloned()
                .ok_or_else(|| WalletError::Invalid("no change key".into())),
            Err(e) => Err(e),
        }
    }

    pub(crate) fn address_of(&self, commitment: &Hash32) -> String {
        Address::new(self.state.network, *commitment).encode()
    }

    /// A fresh receiving address.
    pub fn new_address(&mut self, label: Option<&str>) -> Result<Address> {
        let key = self.issue_next(Purpose::Receive)?;
        let address = Address::new(self.state.network, key.commitment);
        if let Some(label) = label {
            self.state
                .labels
                .insert(address.encode(), label.to_string());
        }
        Ok(address)
    }

    /// The address that mining rewards are credited to: the latest key of
    /// the mining chain that was handed out (the first one to begin with).
    pub fn mining_address(&mut self) -> Result<Address> {
        self.ensure_keys()?;
        let latest = self
            .state
            .keys
            .iter()
            .filter(|k| k.path.purpose == Purpose::Mining && k.issued)
            .max_by_key(|k| k.path.index)
            .map(|k| k.commitment);
        let commitment = match latest {
            Some(c) => c,
            None => {
                let path = KeyPath::new(self.state.account, Purpose::Mining, 0);
                let key = self.key_at(path)?;
                self.mark_issued(&path);
                key.commitment
            }
        };
        Ok(Address::new(self.state.network, commitment))
    }

    /// Switches mining to the next key of the mining chain.
    pub fn rotate_mining_address(&mut self) -> Result<Address> {
        let next = self
            .state
            .keys
            .iter()
            .filter(|k| k.path.purpose == Purpose::Mining && k.issued)
            .map(|k| k.path.index + 1)
            .max()
            .unwrap_or(0);
        let path = KeyPath::new(self.state.account, Purpose::Mining, next);
        let key = self.key_at(path)?;
        self.mark_issued(&path);
        Ok(Address::new(self.state.network, key.commitment))
    }

    /// The owner of `commitment`, if the wallet looks for it.
    pub fn owner_of(&self, commitment: &Hash32) -> Option<Owner> {
        self.owners.get(commitment).copied()
    }

    /// Whether `commitment` is the single-owner address of one of the
    /// wallet's keys.
    pub fn is_own_key_address(&self, commitment: &Hash32) -> bool {
        matches!(self.owners.get(commitment), Some(Owner::Key(_)))
    }

    /// Every address of the cache, by chain and index.
    pub fn addresses(&self) -> Vec<AddressInfo> {
        self.state
            .keys
            .iter()
            .map(|k| {
                let address = self.address_of(&k.commitment);
                AddressInfo {
                    label: self.state.labels.get(&address).cloned(),
                    address,
                    path: k.path,
                    used: k.used,
                    issued: k.issued,
                }
            })
            .collect()
    }

    /// The public key bundle of a cached key, derived from the phrase by
    /// this call (about 150 ms): bundles are not kept in the cache. `None`
    /// if the key is not in the cache; empty in a watch-only wallet and in
    /// a locked one, which cannot derive.
    pub fn public_bundle(&self, path: &KeyPath) -> Option<Vec<u8>> {
        let entry = self.key_entry(path)?;
        let Some(master) = &self.master else {
            return Some(Vec::new());
        };
        let bundle = master.secret_bundle(self.state.network, path).public();
        // The cache and the phrase always agree; if they did not, the
        // bundle of another key must not be handed out as this one's.
        (bundle.key_id() == entry.key_id).then(|| bundle.to_bytes().to_vec())
    }

    /// The key ids of the first `receive` and `change` keys and of every
    /// cached mining and name key, for a watch-only wallet.
    pub fn export_watch_only(&mut self, receive: u32, change: u32) -> Result<WatchOnlyExport> {
        let account = self.state.account;
        if receive > 0 {
            self.key_at(KeyPath::new(account, Purpose::Receive, receive - 1))?;
        }
        if change > 0 {
            self.key_at(KeyPath::new(account, Purpose::Change, change - 1))?;
        }
        let mut keys: Vec<(KeyPath, Hash32)> = self
            .state
            .keys
            .iter()
            .filter(|k| match k.path.purpose {
                Purpose::Receive => k.path.index < receive,
                Purpose::Change => k.path.index < change,
                Purpose::Mining | Purpose::Name => true,
                Purpose::Swap | Purpose::Identity => false,
            })
            .map(|k| (k.path, k.key_id))
            .collect();
        keys.sort();
        Ok(WatchOnlyExport {
            network: self.state.network,
            account,
            wallet_id: self.state.wallet_id,
            keys,
        })
    }

    /// Adds the keys of a newer list to a watch-only wallet.
    pub fn extend_watch_only(&mut self, export: &WatchOnlyExport) -> Result<usize> {
        if !self.state.watch_only {
            return invalid("only a watch-only wallet takes a key list");
        }
        if export.network != self.state.network
            || export.account != self.state.account
            || export.wallet_id != self.state.wallet_id
        {
            return invalid("the key list is from another wallet");
        }
        let mut fresh: Vec<KeyEntry> = Vec::new();
        for (path, key_id) in &export.keys {
            match self.key_entry(path) {
                Some(k) if k.key_id != *key_id => {
                    return invalid("the key list contradicts the keys already imported");
                }
                Some(_) => {}
                None => fresh.push(KeyEntry {
                    path: *path,
                    key_id: *key_id,
                    commitment: Policy::single(*key_id)?.commitment(),
                    bundle: Vec::new(),
                    used: false,
                    issued: false,
                }),
            }
        }
        let added = fresh.len();
        if added > 0 {
            self.cache_keys(fresh);
        }
        Ok(added)
    }

    /// Watches a commitment the wallet holds no key for. Blocks the wallet
    /// has scanned already are not looked at again: call
    /// [`Wallet::rescan_from`] if the address may have a history.
    pub fn watch_address(&mut self, address: &str, label: &str) -> Result<()> {
        let a = Address::decode_for(self.state.network, address)
            .map_err(|e| WalletError::Invalid(format!("address: {e}")))?;
        if !self
            .state
            .watch
            .iter()
            .any(|w| w.commitment == a.commitment)
        {
            self.state.watch.push(WatchEntry {
                commitment: a.commitment,
                label: label.to_string(),
            });
            self.rebuild_index();
        }
        Ok(())
    }

    // ---- Labels and the address book ----

    pub fn set_label(&mut self, address: &str, label: &str) {
        if label.is_empty() {
            self.state.labels.remove(address);
        } else {
            self.state
                .labels
                .insert(address.to_string(), label.to_string());
        }
    }

    pub fn add_contact(&mut self, contact: Contact) -> Result<()> {
        let a = Address::decode_for(self.state.network, &contact.address)
            .map_err(|e| WalletError::Invalid(format!("contact address: {e}")))?;
        let canonical = a.encode();
        self.state.address_book.retain(|c| c.address != canonical);
        self.state.address_book.push(Contact {
            address: canonical,
            ..contact
        });
        Ok(())
    }

    pub fn contacts(&self) -> &[Contact] {
        &self.state.address_book
    }

    // ---- Persistence ----

    fn plaintext(&self) -> Result<zeroize::Zeroizing<Vec<u8>>> {
        if self.is_locked() {
            // The phrase is not in memory: saving now would drop it.
            return Err(WalletError::Locked);
        }
        encode_plaintext(&self.state, &self.secrets)
    }

    /// Encrypts the wallet with `password` and writes it to `path`
    /// (atomically). Later [`Wallet::save`] calls write to the same file
    /// with the same key. Real wallets pass [`Argon2Params::STRONG`].
    pub fn save_as(&mut self, path: &Path, password: &str, kdf: Argon2Params) -> Result<()> {
        let key = FileKey::from_password(password, kdf)?;
        key.save(WALLET_MAGIC, path, &self.plaintext()?)?;
        self.file = Some((path.to_path_buf(), key));
        Ok(())
    }

    /// Writes the current state to the wallet's file.
    pub fn save(&self) -> Result<()> {
        let Some((path, key)) = &self.file else {
            return Err(WalletError::File("the wallet has no file yet".into()));
        };
        key.save(WALLET_MAGIC, path, &self.plaintext()?)
    }

    /// Opens a wallet file. `passphrase` is needed exactly when the wallet
    /// was created with one (it is not stored in the file).
    pub fn open(path: &Path, password: &str, passphrase: Option<&str>) -> Result<Self> {
        let bytes = file::read_file(path)?;
        let (key, plaintext) = FileKey::open_with_password(WALLET_MAGIC, &bytes, password)?;
        let (state, secrets) = decode_plaintext(&plaintext)?;
        let master = Self::master_for(&state, &secrets, passphrase)?;
        Self::assemble(state, secrets, master, Some((path.to_path_buf(), key)))
    }

    fn master_for(
        state: &WalletState,
        secrets: &Secrets,
        passphrase: Option<&str>,
    ) -> Result<Option<MasterSeed>> {
        let Some(entropy) = &secrets.entropy else {
            return Ok(None);
        };
        let passphrase = passphrase.unwrap_or("");
        if state.uses_passphrase == passphrase.is_empty() {
            return Err(WalletError::WrongPassphrase);
        }
        let master = RecoveryPhrase::from_entropy(entropy).master_seed(passphrase);
        if master.wallet_id(state.network, state.account) != state.wallet_id {
            return Err(WalletError::WrongPassphrase);
        }
        Ok(Some(master))
    }

    /// Writes an encrypted copy of the wallet to `destination`, which must
    /// not exist. With `password` the copy gets its own password and salt;
    /// without, it opens with the wallet's password.
    pub fn export_backup(
        &self,
        destination: &Path,
        password: Option<(&str, Argon2Params)>,
    ) -> Result<()> {
        let plaintext = self.plaintext()?;
        let bytes = match (password, &self.file) {
            (Some((pw, kdf)), _) => {
                FileKey::from_password(pw, kdf)?.seal(WALLET_MAGIC, &plaintext)?
            }
            (None, Some((_, key))) => key.seal(WALLET_MAGIC, &plaintext)?,
            (None, None) => {
                return Err(WalletError::File(
                    "the wallet has no file key yet: give the backup a password".into(),
                ));
            }
        };
        file::write_new(destination, &bytes)
    }

    // ---- The wallet's view of the chain ----

    /// Height of the last block the wallet has scanned.
    pub fn height(&self) -> Option<u64> {
        self.state.scan.recent.last().map(|r| r.height)
    }

    /// Height of the block the next transaction would be in.
    pub fn next_height(&self) -> u64 {
        self.state.scan.next_height
    }

    /// Median time past of the last scanned block (what `after_time` locks
    /// of the next block's transactions are compared with).
    pub fn median_time_past(&self) -> u64 {
        let history: Vec<(u64, u128)> =
            self.state.scan.recent.iter().map(|r| (r.time, 0)).collect();
        median_time_past(&history)
    }

    pub(crate) fn tx_context(&self) -> TxContext<'_> {
        TxContext {
            params: &self.params,
            domain: self.domain,
            height: self.next_height(),
            mtp: self.median_time_past(),
        }
    }

    /// Fails unless the wallet has scanned up to the source's tip.
    pub(crate) fn require_synced(&self, source: &dyn ChainSource) -> Result<()> {
        let tip = source.tip()?;
        match self.state.scan.recent.last() {
            Some(r) if r.height == tip.height && r.hash == tip.hash => Ok(()),
            _ => refused("the wallet is not synchronised with the chain: sync first"),
        }
    }

    /// Outpoints that unconfirmed transactions of this wallet spend.
    fn spent_by_pending(&self) -> HashSet<OutPoint> {
        self.state
            .pending
            .iter()
            .filter(|p| p.status == PendingStatus::Broadcast)
            .flat_map(|p| p.tx.inputs.iter().copied())
            .collect()
    }

    /// Outpoints that must not be chosen for a new transaction: those that
    /// unconfirmed transactions of this wallet spend, and the inputs of
    /// PSQTs it keeps.
    pub(crate) fn reserved(&self) -> HashSet<OutPoint> {
        let mut r = self.spent_by_pending();
        for s in &self.state.psqt_sessions {
            if let Ok(p) = Psqt::from_base64(&s.psqt) {
                r.extend(p.tx.inputs.iter().copied());
            }
        }
        r
    }

    /// Whether a NAME or NAME_COMMIT output is still doing its job (and so
    /// must not be spent as a coin).
    pub(crate) fn is_name_duty(&self, o: &OwnedOutput) -> bool {
        let next = self.next_height();
        match &o.output {
            TxOut::Name { .. } => match &o.name {
                Some(meta) => next <= meta.expiry.saturating_add(self.params.qid_grace),
                // Unknown record: treat as live.
                None => true,
            },
            TxOut::NameCommit { .. } => {
                next.saturating_sub(o.height) <= self.params.qid_commit_max
                    && self
                        .state
                        .name_commits
                        .iter()
                        .any(|c| c.outpoint == o.outpoint)
            }
            _ => false,
        }
    }

    fn is_mature(&self, o: &OwnedOutput) -> bool {
        !o.reward || self.next_height() >= o.height.saturating_add(self.params.reward_maturity)
    }

    /// The unconfirmed transactions of the wallet with their depth in the
    /// chain of the wallet's unconfirmed transactions and whether only the
    /// wallet funded them (see [`PendingNode`]).
    ///
    /// A transaction counts as trusted when every input is an unspent coin
    /// under one of the wallet's keys, or a PAY output to one of its keys
    /// of another trusted unconfirmed transaction of the wallet (a
    /// reorganisation returns whole chains of them to the pool).
    pub(crate) fn pending_graph(&self) -> HashMap<Hash32, PendingNode> {
        let live: HashMap<Hash32, &PendingTx> = self
            .state
            .pending
            .iter()
            .filter(|p| p.status == PendingStatus::Broadcast)
            .map(|p| (p.txid, p))
            .collect();
        // A replaced payment may win in a block which is then disconnected.
        // Both alternatives can now be marked Broadcast. Keep their inputs
        // reserved, and never credit two payouts backed by the same coin.
        let mut seen = HashSet::new();
        let mut contested = HashSet::new();
        for input in live.values().flat_map(|p| &p.tx.inputs) {
            if !seen.insert(*input) {
                contested.insert(*input);
            }
        }
        let mut graph: HashMap<Hash32, PendingNode> = HashMap::with_capacity(live.len());
        loop {
            let before = graph.len();
            for p in live.values() {
                if graph.contains_key(&p.txid) {
                    continue;
                }
                // Parents first: a transaction is placed once every
                // unconfirmed parent of the wallet is.
                if p.tx.inputs.iter().any(|i| {
                    i.txid != p.txid && live.contains_key(&i.txid) && !graph.contains_key(&i.txid)
                }) {
                    continue;
                }
                let mut depth = 1usize;
                let mut trusted = !p.tx.inputs.is_empty();
                let mut ambiguous = false;
                for i in &p.tx.inputs {
                    ambiguous |= contested.contains(i);
                    match (live.get(&i.txid), graph.get(&i.txid)) {
                        (Some(parent), Some(node)) => {
                            depth = depth.max(node.depth.saturating_add(1));
                            ambiguous |= node.ambiguous;
                            let own_change = matches!(
                                parent.tx.outputs.get(i.index as usize),
                                Some(TxOut::Pay { commitment, .. })
                                    if self.is_own_key_address(commitment)
                            );
                            trusted &= node.trusted && own_change;
                        }
                        _ => {
                            trusted &= self.state.outputs.get(i).is_some_and(|o| {
                                o.spent.is_none()
                                    && self.is_mature(o)
                                    && matches!(o.owner, Owner::Key(_))
                            });
                        }
                    }
                }
                graph.insert(
                    p.txid,
                    PendingNode {
                        depth,
                        trusted: trusted && !ambiguous,
                        ambiguous,
                    },
                );
            }
            if graph.len() == before {
                break;
            }
        }
        graph
    }

    /// The change of the wallet's own unconfirmed transactions (see
    /// [`UnconfirmedCoin`]) that no other unconfirmed transaction of the
    /// wallet spends, whatever the setting of
    /// [`Wallet::set_spend_unconfirmed_change`].
    pub fn unconfirmed_change(&self) -> Vec<UnconfirmedCoin> {
        let graph = self.pending_graph();
        let spent = self.spent_by_pending();
        let mut out = Vec::new();
        for p in &self.state.pending {
            let Some(node) = graph.get(&p.txid).filter(|n| n.trusted) else {
                continue;
            };
            for (i, o) in p.tx.outputs.iter().enumerate() {
                let (TxOut::Pay { commitment, .. }, Ok(index)) = (o, u32::try_from(i)) else {
                    continue;
                };
                let Some(owner @ Owner::Key(_)) = self.owners.get(commitment).copied() else {
                    continue;
                };
                let outpoint = OutPoint {
                    txid: p.txid,
                    index,
                };
                if spent.contains(&outpoint) {
                    continue;
                }
                out.push(UnconfirmedCoin {
                    coin: OwnedOutput {
                        outpoint,
                        output: o.clone(),
                        height: p.submitted_height.saturating_add(1),
                        reward: false,
                        owner,
                        spent: None,
                        name: None,
                    },
                    depth: node.depth,
                });
            }
        }
        out
    }

    /// An output of a trusted unconfirmed transaction of the wallet that
    /// pays one of its keys, as a coin (spent by another unconfirmed
    /// transaction of the wallet or not).
    pub(crate) fn pending_own_output(&self, outpoint: &OutPoint) -> Option<OwnedOutput> {
        let p = self
            .state
            .pending
            .iter()
            .find(|p| p.txid == outpoint.txid && p.status == PendingStatus::Broadcast)?;
        let o = p.tx.outputs.get(outpoint.index as usize)?;
        let TxOut::Pay { commitment, .. } = o else {
            return None;
        };
        let owner @ Owner::Key(_) = self.owners.get(commitment).copied()? else {
            return None;
        };
        if !self.pending_graph().get(&p.txid).is_some_and(|n| n.trusted) {
            return None;
        }
        Some(OwnedOutput {
            outpoint: *outpoint,
            output: o.clone(),
            height: p.submitted_height.saturating_add(1),
            reward: false,
            owner,
            spent: None,
            name: None,
        })
    }

    /// What each address of the wallet's keys holds in PAY outputs, counted
    /// as [`Wallet::balance`] counts: a coin that an unconfirmed transaction
    /// of the wallet spends is not counted, the output that transaction
    /// pays back is counted as unconfirmed.
    pub fn address_balances(&self) -> HashMap<Hash32, AddressBalance> {
        let reserved = self.spent_by_pending();
        let mut out: HashMap<Hash32, AddressBalance> = HashMap::new();
        for o in self.state.outputs.values() {
            if let (TxOut::Pay { value, commitment }, Owner::Key(_), None) =
                (&o.output, o.owner, o.spent)
                && !reserved.contains(&o.outpoint)
            {
                let e = out.entry(*commitment).or_default();
                e.confirmed = e.confirmed.saturating_add(*value);
            }
        }
        let graph = self.pending_graph();
        for p in &self.state.pending {
            if graph.get(&p.txid).is_none_or(|node| node.ambiguous) {
                continue;
            }
            for (i, o) in p.tx.outputs.iter().enumerate() {
                let spent_again = u32::try_from(i).is_ok_and(|index| {
                    reserved.contains(&OutPoint {
                        txid: p.txid,
                        index,
                    })
                });
                if let TxOut::Pay { value, commitment } = o
                    && !spent_again
                    && self.is_own_key_address(commitment)
                {
                    let e = out.entry(*commitment).or_default();
                    e.unconfirmed = e.unconfirmed.saturating_add(*value);
                }
            }
        }
        out
    }

    /// The balance as of the last scanned block.
    pub fn balance(&self) -> Balance {
        // An output that an unconfirmed transaction of the wallet spends is
        // left out; what that transaction pays back shows as unconfirmed.
        let reserved = self.spent_by_pending();
        let mut b = Balance::default();
        for o in self.state.outputs.values() {
            if o.spent.is_some() || reserved.contains(&o.outpoint) {
                continue;
            }
            let v = o.output.value();
            let slot = match o.owner {
                Owner::Watch => &mut b.watched,
                Owner::Contract { .. } => &mut b.locked_in_contracts,
                Owner::Key(_) if self.is_name_duty(o) => &mut b.names,
                Owner::Key(_) if !self.is_mature(o) => &mut b.immature,
                Owner::Key(_) => &mut b.available,
            };
            *slot = slot.saturating_add(v);
        }
        let graph = self.pending_graph();
        for p in &self.state.pending {
            let Some(node) = graph.get(&p.txid).filter(|node| !node.ambiguous) else {
                continue;
            };
            for (i, out) in p.tx.outputs.iter().enumerate() {
                let spent_again = u32::try_from(i).is_ok_and(|index| {
                    reserved.contains(&OutPoint {
                        txid: p.txid,
                        index,
                    })
                });
                if spent_again {
                    continue;
                }
                if let Some(c) = out.commitment()
                    && self.is_own_key_address(c)
                {
                    let slot = if node.trusted {
                        &mut b.unconfirmed
                    } else {
                        &mut b.unconfirmed_untrusted
                    };
                    *slot = slot.saturating_add(out.value());
                }
            }
        }
        b
    }

    /// The wallet's own coins that the next block may spend: unspent,
    /// mature, not reserved, under the single-owner policy of a key, and
    /// not a name record or pre-commitment on duty.
    pub fn spendable_coins(&self) -> Vec<&OwnedOutput> {
        let reserved = self.reserved();
        self.state
            .outputs
            .values()
            .filter(|o| {
                o.spent.is_none()
                    && matches!(o.owner, Owner::Key(_))
                    && !reserved.contains(&o.outpoint)
                    && self.is_mature(o)
                    && !self.is_name_duty(o)
            })
            .collect()
    }

    /// The unconfirmed change a new transaction may spend: what
    /// [`Wallet::unconfirmed_change`] lists, not reserved by a stored PSQT,
    /// and less than [`MAX_UNCONFIRMED_CHAIN`] deep, so that a transaction
    /// spending it is still relayed, and allowed by the optional client
    /// filter. Empty unless
    /// [`Wallet::set_spend_unconfirmed_change`] is on.
    pub fn spendable_unconfirmed_change(&self) -> Vec<UnconfirmedCoin> {
        if !self.spend_unconfirmed_change {
            return Vec::new();
        }
        let reserved = self.reserved();
        self.unconfirmed_change()
            .into_iter()
            .filter(|c| {
                c.depth < MAX_UNCONFIRMED_CHAIN
                    && !reserved.contains(&c.coin.outpoint)
                    && self
                        .unconfirmed_change_allowlist
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(&c.coin.outpoint))
            })
            .collect()
    }

    /// Total value eligible for ordinary payments, before network fees,
    /// input costs and transaction size limits. Excludes active PSQT
    /// reservations and applies the same change policy as coin selection.
    pub fn spendable_balance(&self) -> u64 {
        self.spendable_coins()
            .into_iter()
            .map(|c| c.output.value())
            .chain(
                self.spendable_unconfirmed_change()
                    .into_iter()
                    .map(|c| c.coin.output.value()),
            )
            .fold(0, u64::saturating_add)
    }

    /// Recheck a new ordinary payment against the current coin selection
    /// rules before signing and again before committing it. A parent that
    /// confirmed in the meantime is accepted as a confirmed coin. A lost
    /// parent, a reservation or a conflict invalidates the review.
    ///
    /// This is for fresh single-owner sends, not replacements, contract
    /// spends, saved PSQTs or historical transaction validation.
    pub fn check_change_inputs(&self, inputs: &[OutPoint]) -> Result<()> {
        let mut remaining: HashSet<_> = inputs.iter().copied().collect();
        if remaining.is_empty() || remaining.len() != inputs.len() {
            return invalid("a payment needs distinct inputs");
        }
        for coin in self.spendable_coins() {
            remaining.remove(&coin.outpoint);
        }
        if !remaining.is_empty() {
            for change in self.spendable_unconfirmed_change() {
                remaining.remove(&change.coin.outpoint);
            }
        }
        if !remaining.is_empty() {
            return refused(
                "a payment input is no longer spendable: refresh and review the payment again",
            );
        }
        Ok(())
    }

    /// Every coin a new transaction may spend: [`Wallet::spendable_coins`]
    /// and then [`Wallet::spendable_unconfirmed_change`].
    pub fn coins_for_spending(&self) -> Vec<OwnedOutput> {
        let mut coins: Vec<OwnedOutput> = self.spendable_coins().into_iter().cloned().collect();
        coins.extend(
            self.spendable_unconfirmed_change()
                .into_iter()
                .map(|c| c.coin),
        );
        coins
    }

    /// Every output the wallet knows that is not spent in a block.
    pub fn unspent_outputs(&self) -> Vec<&OwnedOutput> {
        self.state
            .outputs
            .values()
            .filter(|o| o.spent.is_none())
            .collect()
    }

    /// The wallet's unconfirmed transactions and recently confirmed ones.
    pub fn pending(&self) -> &[PendingTx] {
        &self.state.pending
    }

    /// Things the user should be told.
    pub fn warnings(&self) -> Vec<WalletWarning> {
        let mut out = Vec::new();
        if self.state.watch_only {
            let gap = self.state.settings.gap_limit;
            for purpose in [Purpose::Receive, Purpose::Change] {
                let remaining = self
                    .state
                    .keys
                    .iter()
                    .filter(|k| k.path.purpose == purpose && !k.used && !k.issued)
                    .count() as u32;
                if remaining < gap {
                    out.push(WalletWarning::WatchRangeLow { purpose, remaining });
                }
            }
        }
        if self.file.as_ref().is_some_and(|(_, k)| k.is_weak()) {
            out.push(WalletWarning::WeakFileProtection);
        }
        for c in &self.state.contracts {
            if !c.backup_confirmed && !c.own_keys.is_empty() {
                out.push(WalletWarning::ContractNotBackedUp {
                    commitment: c.commitment,
                });
            }
        }
        out
    }

    // ---- PSQT sessions ----

    /// Keeps a PSQT in the wallet file until it is complete. Its inputs
    /// are not used for anything else meanwhile.
    pub fn store_psqt(&mut self, psqt: &Psqt, label: &str) {
        let id = hex::encode(psqt.txid());
        self.state.psqt_sessions.retain(|s| s.id != id);
        self.state.psqt_sessions.push(PsqtSession {
            id,
            label: label.to_string(),
            psqt: psqt.to_base64(),
            updated_height: self.next_height().saturating_sub(1),
        });
    }

    pub fn stored_psqt(&self, txid: &Hash32) -> Result<Psqt> {
        let id = hex::encode(txid);
        match self.state.psqt_sessions.iter().find(|s| s.id == id) {
            Some(s) => Psqt::from_base64(&s.psqt),
            None => Err(WalletError::Psqt("no such stored PSQT".into())),
        }
    }

    pub fn drop_psqt(&mut self, txid: &Hash32) {
        let id = hex::encode(txid);
        self.state.psqt_sessions.retain(|s| s.id != id);
    }

    // ---- Signing ----

    /// What `psqt` would do to this wallet: which inputs are its own, which
    /// it would sign, which outputs come back to it, and what it loses.
    /// A wallet shows this before signing a PSQT that came from elsewhere.
    pub fn review_psqt(&self, psqt: &Psqt) -> Result<PsqtReview> {
        let summary = psqt.inspect()?;
        let mut review = PsqtReview {
            summary,
            own_inputs: Vec::new(),
            signable_inputs: Vec::new(),
            mismatched_inputs: Vec::new(),
            own_outputs: Vec::new(),
            spent_from_wallet: 0,
            paid_to_wallet: 0,
        };
        for (i, (entry, outpoint)) in psqt.inputs.iter().zip(&psqt.tx.inputs).enumerate() {
            if let Some(o) = self.state.outputs.get(outpoint) {
                review.own_inputs.push(i);
                if o.output != entry.spent
                    || o.height != entry.spent_height
                    || o.reward != entry.reward
                {
                    review.mismatched_inputs.push(i);
                }
                if matches!(o.owner, Owner::Key(_)) {
                    review.spent_from_wallet =
                        review.spent_from_wallet.saturating_add(o.output.value());
                }
            }
            if let Ok(policy) = Policy::decode(&entry.policy)
                && let Some(branch) = policy.branch(entry.branch)
            {
                // Only a pair that verifies counts: a made-up entry in the
                // place of one of this wallet's keys is still to be signed.
                let verified = Self::verified_signers(psqt, i)?;
                let complete = verified.len();
                let mine = branch.keys.iter().enumerate().any(|(j, k)| {
                    self.key_ids.contains_key(k)
                        && !verified.iter().any(|done| usize::from(*done) == j)
                });
                if mine && complete < branch.k as usize && !self.state.watch_only {
                    review.signable_inputs.push(i);
                }
            }
        }
        for (i, (out, meta)) in psqt.tx.outputs.iter().zip(&psqt.outputs).enumerate() {
            let Some(commitment) = out.commitment() else {
                continue;
            };
            let mut own = self.is_own_key_address(commitment);
            // A key beyond the cache: the hint names it, the wallet checks.
            if !own
                && let Some(path) = meta.hint
                && path.account == self.state.account
                && let Some(master) = &self.master
            {
                own = derive_entry(master, self.state.network, path)?.commitment == *commitment;
            }
            if own {
                review.own_outputs.push(i);
                review.paid_to_wallet = review.paid_to_wallet.saturating_add(out.value());
            }
        }
        Ok(review)
    }

    /// The key indexes whose authorization for `input` is complete and
    /// verifies. An entry with both components that does not verify is not
    /// an authorization.
    fn verified_signers(psqt: &Psqt, input: usize) -> Result<Vec<u8>> {
        let Some(entry) = psqt.inputs.get(input) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for a in &entry.auths {
            if a.has_both() && psqt.verify_pair(input, a)? {
                out.push(a.key_index);
            }
        }
        Ok(out)
    }

    /// Forgets an unconfirmed transaction of this wallet, so that the coins
    /// it spends can be used again. For a transaction the network dropped.
    /// If it is confirmed after all, the wallet sees it like any other.
    ///
    /// The unconfirmed transactions of the wallet that spend its outputs
    /// (its change, recursively) cannot be confirmed without it and are
    /// forgotten with it.
    pub fn abandon_pending(&mut self, txid: &Hash32) -> Result<()> {
        if !self
            .state
            .pending
            .iter()
            .any(|p| p.txid == *txid && p.status == PendingStatus::Broadcast)
        {
            return invalid("no unconfirmed transaction of this wallet has that id");
        }
        let mut gone = self.pending_descendants(txid);
        gone.push(*txid);
        self.clear_change_evidence();
        self.state
            .pending
            .retain(|p| !(gone.contains(&p.txid) && p.status == PendingStatus::Broadcast));
        Ok(())
    }

    /// The unconfirmed transactions of the wallet that spend an output of
    /// `txid`, directly or through others, `txid` not included.
    pub fn pending_descendants(&self, txid: &Hash32) -> Vec<Hash32> {
        let mut out: Vec<Hash32> = Vec::new();
        let mut stack = vec![*txid];
        while let Some(parent) = stack.pop() {
            for p in &self.state.pending {
                if p.status == PendingStatus::Broadcast
                    && p.txid != *txid
                    && !out.contains(&p.txid)
                    && p.tx.inputs.iter().any(|i| i.txid == parent)
                {
                    out.push(p.txid);
                    stack.push(p.txid);
                }
            }
        }
        out
    }

    /// Signs every input of `psqt` this wallet holds a needed key for.
    ///
    /// Before anything is signed:
    ///
    /// * the PSQT must be well formed and for this wallet's network;
    /// * every spent output the wallet knows from its own records must be
    ///   shown exactly as recorded, and with `opts.source` the others must
    ///   be shown exactly as the chain has them. A PSQT that shows another
    ///   value or commitment is refused. (The signature commits to the
    ///   outputs as shown in any case.)
    ///
    /// Signatures are made in parallel, about two seconds each. If the
    /// cancel flag stops the work, the signatures already made stay in
    /// `psqt` and the call returns [`WalletError::SigningInterrupted`];
    /// calling again continues. Nothing but [`Wallet::finalize_psqt`] turns
    /// a PSQT into a transaction, and it refuses an incomplete one.
    pub fn sign_psqt(&self, psqt: &mut Psqt, opts: &SignOptions) -> Result<SignReport> {
        let master = self.master()?;
        psqt.check()?;
        if psqt.domain != self.domain {
            return Err(WalletError::Psqt(
                "the PSQT is for another network or another chain".into(),
            ));
        }
        let mut report = SignReport::default();
        for (i, (entry, outpoint)) in psqt.inputs.iter().zip(&psqt.tx.inputs).enumerate() {
            let shown = Utxo {
                output: entry.spent.clone(),
                height: entry.spent_height,
                reward: entry.reward,
            };
            let known = match self
                .state
                .outputs
                .get(outpoint)
                .cloned()
                .or_else(|| self.pending_own_output(outpoint))
            {
                Some(o) => Some(Utxo {
                    output: o.output,
                    height: o.height,
                    reward: o.reward,
                }),
                None => match opts.source {
                    Some(source) => match source.utxo(outpoint)? {
                        Some(u) => Some(u),
                        None => {
                            return Err(WalletError::Psqt(format!(
                                "input {i} spends an output that does not exist or is spent"
                            )));
                        }
                    },
                    None => None,
                },
            };
            // Change of the wallet's own transaction that was planned while
            // unconfirmed and confirmed since: its height was not known
            // when it was planned. Heights matter for rewards only, and
            // signatures do not commit to them.
            let own_change_confirmed = |u: &Utxo| {
                u.output == shown.output
                    && !u.reward
                    && !shown.reward
                    && self.state.pending.iter().any(|p| p.txid == outpoint.txid)
            };
            match known {
                Some(u) if u != shown && !own_change_confirmed(&u) => {
                    return Err(WalletError::Psqt(format!(
                        "input {i}: the spent output shown (value {}) is not the real one (value {})",
                        shown.output.value(),
                        u.output.value()
                    )));
                }
                Some(_) => {}
                None => report.unverified_inputs.push(i),
            }
        }

        struct Job {
            input: usize,
            key_index: u8,
            path: KeyPath,
            key_id: Hash32,
            flag: SighashFlag,
            message: Hash32,
        }
        let mut jobs: Vec<Job> = Vec::new();
        let mut fill: Vec<(usize, [u8; 32])> = Vec::new();
        for (i, entry) in psqt.inputs.iter().enumerate() {
            if entry.policy.is_empty() || opts.only_inputs.is_some_and(|only| !only.contains(&i)) {
                continue;
            }
            let policy = Policy::decode(&entry.policy)?;
            let Some(branch) = policy.branch(entry.branch) else {
                continue;
            };
            // A preimage this wallet knows is revealed only in a branch it
            // spends through itself, never in someone else's.
            if let (Some(lock), None) = (&branch.hashlock, &entry.preimage)
                && let Some(p) = self.secrets.items.get(lock)
                && branch.keys.iter().any(|k| self.key_ids.contains_key(k))
            {
                fill.push((i, **p));
            }
            // A pair counts only if it verifies. An entry in the place of
            // one of this wallet's keys that does not (a lone component, or
            // a pair somebody made up) is signed over and replaced.
            let complete = Self::verified_signers(psqt, i)?;
            let mut need = (branch.k as usize).saturating_sub(complete.len());
            for (j, key_id) in branch.keys.iter().enumerate() {
                if need == 0 {
                    break;
                }
                let Ok(key_index) = u8::try_from(j) else {
                    break;
                };
                if complete.contains(&key_index) {
                    continue;
                }
                let path = match self.key_ids.get(key_id) {
                    Some(path) => *path,
                    None => {
                        // A key beyond the cache: a hint may name it. The
                        // hint is believed only if deriving its path gives
                        // exactly the key the policy names.
                        let hinted = entry
                            .hints
                            .iter()
                            .find(|h| h.key_index == key_index)
                            .map(|h| h.path)
                            .filter(|p| p.account == self.state.account);
                        match hinted {
                            Some(p)
                                if derive_entry(master, self.state.network, p)?.key_id
                                    == *key_id =>
                            {
                                p
                            }
                            _ => continue,
                        }
                    }
                };
                let Some(flag) = SighashFlag::from_u8(entry.sighash) else {
                    continue;
                };
                if flag != SighashFlag::All && !opts.allow_non_all {
                    return refused(format!(
                        "input {i} asks for signature hash flag {:#04x}; a signature under it lets others change the transaction",
                        entry.sighash
                    ));
                }
                if entry
                    .auths
                    .iter()
                    .any(|a| a.key_index == key_index && a.has_both())
                {
                    report.invalid_replaced.push((i, key_index));
                }
                jobs.push(Job {
                    input: i,
                    key_index,
                    path,
                    key_id: *key_id,
                    flag,
                    message: psqt.auth_message(i, key_index, flag)?,
                });
                need -= 1;
            }
        }
        for (i, preimage) in fill {
            psqt.set_preimage(i, preimage)?;
        }

        let total = jobs.len();
        let done = AtomicUsize::new(0);
        // Only these two options cross into the signing threads.
        let cancel = opts.cancel;
        let progress = opts.progress;
        let cancelled = || cancel.is_some_and(|c| c.load(Ordering::SeqCst));
        let network = self.state.network;
        let batch = opts.batch.unwrap_or(total).max(1);
        let mut interrupted = false;
        for chunk in jobs.chunks(batch) {
            if cancelled() {
                interrupted = true;
                break;
            }
            type Signed = Option<(KeyBundle, AuthSignatures)>;
            let results: Vec<Result<Signed>> = chunk
                .par_iter()
                .map(|job| {
                    if cancelled() {
                        return Ok(None);
                    }
                    let secret = master.secret_bundle(network, &job.path);
                    let bundle = secret.public();
                    if bundle.key_id() != job.key_id {
                        // A hint that pointed at the wrong key.
                        return Ok(None);
                    }
                    let signatures = secret
                        .sign_auth(&job.message)
                        .map_err(|_| WalletError::Randomness)?;
                    let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                    if let Some(progress) = progress {
                        progress(n, total);
                    }
                    Ok(Some((bundle, signatures)))
                })
                .collect();
            for (job, result) in chunk.iter().zip(results) {
                match result? {
                    Some((bundle, signatures)) => {
                        psqt.add_signature(
                            job.input,
                            job.key_index,
                            job.flag,
                            &bundle,
                            &signatures,
                        )?;
                        report.signed += 1;
                    }
                    None => interrupted |= cancelled(),
                }
            }
        }
        if interrupted {
            return Err(WalletError::SigningInterrupted {
                done: report.signed,
                total,
            });
        }
        Ok(report)
    }

    /// The dry run. Finalizes `psqt` and validates the fully signed
    /// transaction with the consensus code of `qubiqoin-core` against the
    /// wallet's view of the chain (its own outputs, the chain source for
    /// everything else), in the context of the next block, signatures
    /// included. The fee beyond a consensus name fee must not exceed
    /// `fee_ceiling` (the wallet's setting when `None`).
    ///
    /// This is the only way to obtain a [`VerifiedTx`].
    pub fn finalize_psqt(
        &self,
        psqt: &mut Psqt,
        source: &dyn ChainSource,
        fee_ceiling: Option<u64>,
    ) -> Result<VerifiedTx> {
        self.require_synced(source)?;
        let planned_size = psqt.final_size();
        let ctx = self.tx_context();
        let view = WalletView {
            wallet: self,
            source,
        };
        let effects = psqt.finalize(&ctx, &view)?;
        let tx = psqt.extract()?;
        if planned_size != Some(effects.size) || tx.encoded_len() != effects.size {
            return Err(WalletError::Psqt(
                "the signed transaction does not have the size that was planned".into(),
            ));
        }
        let ceiling = fee_ceiling.unwrap_or(self.state.settings.fee_ceiling);
        let relay_fee = effects.fee.saturating_sub(name_fee(&tx));
        if relay_fee > ceiling {
            return Err(WalletError::FeeAboveCeiling {
                fee: relay_fee,
                ceiling,
            });
        }
        Ok(VerifiedTx {
            txid: effects.txid,
            fee: effects.fee,
            size: effects.size,
            tx,
        })
    }

    /// Validates an already signed transaction exactly as
    /// [`Wallet::finalize_psqt`] does. For transactions that did not come
    /// out of a PSQT of this wallet.
    pub fn dry_run(
        &self,
        tx: &Transaction,
        source: &dyn ChainSource,
        fee_ceiling: Option<u64>,
    ) -> Result<VerifiedTx> {
        self.require_synced(source)?;
        let ctx = self.tx_context();
        let view = WalletView {
            wallet: self,
            source,
        };
        let pending = qubiqoin_core::consensus::check_tx(
            &ctx,
            &view,
            &qubiqoin_core::consensus::TxOverlay::new(),
            tx,
        )?;
        let effects = pending.verify_signatures(tx)?;
        let ceiling = fee_ceiling.unwrap_or(self.state.settings.fee_ceiling);
        let relay_fee = effects.fee.saturating_sub(name_fee(tx));
        if relay_fee > ceiling {
            return Err(WalletError::FeeAboveCeiling {
                fee: relay_fee,
                ceiling,
            });
        }
        Ok(VerifiedTx {
            txid: effects.txid,
            fee: effects.fee,
            size: effects.size,
            tx: tx.clone(),
        })
    }

    /// Records a verified transaction as an unconfirmed transaction of this
    /// wallet, **before** any node is asked to take it: its inputs are not
    /// used for anything else from now on. An unconfirmed transaction of
    /// this wallet that spends one of the same outputs is marked as
    /// replaced. Returns what [`Wallet::uncommit`] needs to take the step
    /// back.
    ///
    /// Save the wallet after this and before the transaction is handed to
    /// a node: a transaction a node may have must never be one the wallet
    /// has forgotten.
    pub fn commit(&mut self, tx: VerifiedTx) -> Committed {
        let txid = tx.txid;
        let inputs: HashSet<OutPoint> = tx.tx.inputs.iter().copied().collect();
        if let Some(allowed) = &mut self.unconfirmed_change_allowlist {
            // Commit precedes submission. Even a resubmission with the
            // same transaction id needs fresh evidence of acceptance.
            allowed.retain(|point| point.txid != txid && !inputs.contains(point));
        }
        let mut replaces = None;
        let mut replaced = Vec::new();
        for p in self.state.pending.iter_mut() {
            if p.status == PendingStatus::Broadcast
                && p.txid != txid
                && p.tx.inputs.iter().any(|i| inputs.contains(i))
            {
                p.status = PendingStatus::Replaced { by: txid };
                replaces = Some(p.txid);
                replaced.push(p.txid);
            }
        }
        // What spent the change of a replaced transaction goes with it.
        let mut orphans: Vec<Hash32> = Vec::new();
        for r in &replaced {
            for d in self.pending_descendants(r) {
                if d != txid && !orphans.contains(&d) {
                    orphans.push(d);
                }
            }
        }
        for p in self.state.pending.iter_mut() {
            if orphans.contains(&p.txid) {
                p.status = PendingStatus::Replaced { by: txid };
                replaced.push(p.txid);
            }
        }
        let mut newly_paid = Vec::new();
        for out in &tx.tx.outputs {
            if let Some(c) = out.commitment()
                && !self.owners.contains_key(c)
            {
                let address = self.address_of(c);
                if self.state.paid_addresses.insert(address.clone()) {
                    newly_paid.push(address);
                }
            }
        }
        self.state.pending.retain(|p| p.txid != txid);
        self.state.pending.push(PendingTx {
            txid,
            tx: tx.tx,
            fee: tx.fee,
            submitted_height: self.next_height().saturating_sub(1),
            status: PendingStatus::Broadcast,
            replaces,
        });
        self.drop_psqt(&txid);
        Committed {
            txid,
            replaced,
            newly_paid,
        }
    }

    /// Takes [`Wallet::commit`] back, for a transaction that every node
    /// asked refused outright (so that none of them holds it): the
    /// transaction is forgotten, its inputs are free again, and the
    /// transactions it had replaced are unconfirmed again.
    ///
    /// Never call this for a transaction whose fate is not known (a node
    /// did not answer, or answered with an error that is not a refusal).
    pub fn uncommit(&mut self, committed: &Committed) {
        self.state
            .pending
            .retain(|p| !(p.txid == committed.txid && p.status == PendingStatus::Broadcast));
        for p in self.state.pending.iter_mut() {
            if p.status == (PendingStatus::Replaced { by: committed.txid })
                && committed.replaced.contains(&p.txid)
            {
                p.status = PendingStatus::Broadcast;
            }
        }
        for address in &committed.newly_paid {
            self.state.paid_addresses.remove(address);
        }
    }

    /// Records a verified transaction as pending and then hands it to the
    /// network, and says what the network answered.
    ///
    /// * The source took it: [`Submission::Accepted`].
    /// * The source refused it by a rule ([`SourceError::Rejected`]): the
    ///   wallet forgets the transaction, its coins are free again, and the
    ///   refusal is returned as the error (`WalletError::Source`, whose
    ///   text starts with `rejected`).
    /// * Anything else (no answer, a broken connection, an error that is
    ///   not a refusal): **the outcome is not known**. The source may have
    ///   the transaction. It stays recorded as unconfirmed, its coins stay
    ///   reserved, and the call succeeds with [`Submission::Unknown`]. Hand
    ///   it to the network again later with [`Wallet::rebroadcast`]; do not
    ///   build the payment a second time. Only [`Wallet::abandon_pending`]
    ///   frees the coins, and only when no node knows the transaction.
    ///
    /// The wallet is changed in memory by this call whatever the outcome:
    /// save it afterwards.
    pub fn broadcast_tracked(
        &mut self,
        tx: VerifiedTx,
        source: &dyn ChainSource,
    ) -> Result<Broadcast> {
        let signed = tx.tx.clone();
        let committed = self.commit(tx);
        let txid = committed.txid;
        match source.submit_tx(&signed) {
            Ok(id) if id == txid => Ok(Broadcast {
                txid,
                submission: Submission::Accepted,
            }),
            // A source that names another transaction has not told us
            // what became of this one.
            Ok(_) => Ok(Broadcast {
                txid,
                submission: Submission::Unknown(
                    "the source answered with another transaction id".into(),
                ),
            }),
            Err(e @ SourceError::Rejected(_)) => {
                self.uncommit(&committed);
                Err(e.into())
            }
            Err(SourceError::Unavailable(why)) => Ok(Broadcast {
                txid,
                submission: Submission::Unknown(why),
            }),
        }
    }

    /// Hands a verified transaction to the network and remembers it as
    /// pending; returns its id. [`Wallet::broadcast_tracked`] with the
    /// outcome reduced to the id: an `Ok` means the transaction is recorded
    /// in this wallet and either is with the network or will be handed to
    /// it again, an `Err` that the network refused it and nothing is
    /// recorded.
    pub fn broadcast(&mut self, tx: VerifiedTx, source: &dyn ChainSource) -> Result<Hash32> {
        self.broadcast_tracked(tx, source).map(|b| b.txid)
    }

    /// Hands every unconfirmed transaction of this wallet to the network
    /// again (after a reorganisation or a restart), each after the
    /// unconfirmed transactions of the wallet it spends from. Returns how
    /// many the source accepted.
    pub fn rebroadcast(&self, source: &dyn ChainSource) -> usize {
        self.pending_in_order()
            .into_iter()
            .filter(|p| source.submit_tx(&p.tx).is_ok())
            .count()
    }

    /// The unconfirmed transactions of the wallet, parents before the
    /// transactions that spend their outputs.
    pub fn pending_in_order(&self) -> Vec<&PendingTx> {
        let graph = self.pending_graph();
        let mut live: Vec<&PendingTx> = self
            .state
            .pending
            .iter()
            .filter(|p| p.status == PendingStatus::Broadcast)
            .collect();
        live.sort_by_key(|p| graph.get(&p.txid).map_or(usize::MAX, |n| n.depth));
        live
    }

    /// Decodes a PSQT from its Base64 text or its chunk-free binary form.
    pub fn decode_psqt(text_or_bytes: &[u8]) -> Result<Psqt> {
        match core::str::from_utf8(text_or_bytes) {
            Ok(text) if base64_decode(text.trim()).is_ok() => Psqt::from_base64(text),
            _ => Psqt::from_bytes(text_or_bytes),
        }
    }
}

/// The wallet's view of the chain as the consensus code needs it: the
/// wallet's own outputs from its verified scan, everything else from the
/// chain source.
pub(crate) struct WalletView<'a> {
    pub wallet: &'a Wallet,
    pub source: &'a dyn ChainSource,
}

impl RewardView for WalletView<'_> {
    fn pool(&self) -> u64 {
        0
    }
    fn account(&self, _owner: &Hash32) -> Option<Account> {
        None
    }
    fn due_accounts(&self, _max_since: u64, _limit: usize) -> Vec<(Hash32, Account)> {
        Vec::new()
    }
}

impl StateView for WalletView<'_> {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        if let Some(o) = self.wallet.state.outputs.get(outpoint) {
            return Ok(o.spent.is_none().then(|| Utxo {
                output: o.output.clone(),
                height: o.height,
                reward: o.reward,
            }));
        }
        // Change of the wallet's own unconfirmed transaction: the next
        // block may hold both.
        if let Some(o) = self.wallet.pending_own_output(outpoint) {
            return Ok(Some(Utxo {
                output: o.output,
                height: o.height,
                reward: false,
            }));
        }
        self.source
            .utxo(outpoint)
            .map_err(|e| CoreError::Storage(e.to_string()))
    }
    fn name(&self, name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        self.source
            .name_record(name)
            .map(|info| info.map(|i| i.record))
            .map_err(|e| CoreError::Storage(e.to_string()))
    }
    fn main_hash(&self, _height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Ok(None)
    }
    fn share_seen(&self, _hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(false)
    }
}
