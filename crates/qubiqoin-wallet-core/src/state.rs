//! What a wallet remembers: the content of the encrypted wallet file.
//!
//! The plaintext of the file has three parts:
//!
//! ```text
//! plaintext = layout u8 (= 2)
//!          || has_entropy u8 || entropy [48]          (the recovery phrase)
//!          || n_items u32 || ( id [32] || value [32] )[n_items]
//!          || json_len u32 || json [json_len]         (WalletState without its keys)
//!          || n_keys u32 || key [42][n_keys]          (the key table)
//! key       = account u32 || purpose u8 || index u32 || key_id [32] || flags u8
//! flags     = bit 0: used, bit 1: issued; every other bit is zero
//! ```
//!
//! The first part holds everything secret: the entropy of the recovery
//! phrase and the 32-byte secrets the wallet made itself (salts of name
//! pre-commitments, preimages of hash locks), each under a public
//! identifier. It is built in a buffer of its final size, so no partial
//! copy is left behind by a growing allocation. The JSON part holds no key
//! material. The passphrase, if the wallet uses one, is never stored: only
//! the fact that there is one.
//!
//! The key table lists every key the wallet has derived, ascending by path:
//! 42 bytes each. The public key bundle of a key (2,657 bytes) is not
//! stored: it follows from the phrase, and so does the address, which is
//! the commitment of the single-owner policy of `key_id`. Deriving a key
//! takes about 150 ms, which is why the ids are kept at all.
//!
//! Layout 1, which the first version of this software wrote, had no key
//! table: its JSON listed every key with its public key bundle as
//! hexadecimal text, 5,563 bytes per key. Such a file still opens; the
//! bundles are dropped and the next save writes layout 2.

use crate::error::{Result, WalletError};
use crate::guard::GuardSettings;
use crate::keys::{ENTROPY_LEN, KeyPath};
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::policy::Policy;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::{Hash32, Network};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

/// Version of the JSON state.
pub const STATE_SCHEMA: u32 = 1;
/// Blocks whose hashes the wallet keeps to recognise a reorganisation, and
/// the depth to which it can rewind without scanning again from its
/// birthday.
pub const REORG_WINDOW: usize = 288;
/// Default address gap limit of the receive and change chains.
pub const DEFAULT_GAP_LIMIT: u32 = 20;

/// Serde helpers for consensus types, which are stored as text.
pub(crate) mod ser {
    use super::*;
    use serde::de::Error as _;
    use serde::{Deserializer, Serializer};

    pub fn outpoint_to_string(o: &OutPoint) -> String {
        format!("{}:{}", hex::encode(o.txid), o.index)
    }

    pub fn outpoint_from_str(s: &str) -> Option<OutPoint> {
        let (txid_text, index_text) = s.split_once(':')?;
        let txid: Hash32 = hex::decode(txid_text).ok()?.try_into().ok()?;
        let index: u32 = index_text.parse().ok()?;
        // One text per outpoint.
        (index.to_string() == index_text && hex::encode(txid) == txid_text)
            .then_some(OutPoint { txid, index })
    }

    pub mod outpoint {
        use super::*;
        pub fn serialize<S: Serializer>(
            o: &OutPoint,
            s: S,
        ) -> core::result::Result<S::Ok, S::Error> {
            s.serialize_str(&outpoint_to_string(o))
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> core::result::Result<OutPoint, D::Error> {
            let s = String::deserialize(d)?;
            outpoint_from_str(&s).ok_or_else(|| D::Error::custom("malformed outpoint"))
        }
    }

    pub mod txout {
        use super::*;
        pub fn serialize<S: Serializer>(o: &TxOut, s: S) -> core::result::Result<S::Ok, S::Error> {
            s.serialize_str(&hex::encode(o.to_bytes()))
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> core::result::Result<TxOut, D::Error> {
            let s = String::deserialize(d)?;
            let b = hex::decode(s).map_err(D::Error::custom)?;
            TxOut::from_bytes(&b).map_err(D::Error::custom)
        }
    }

    pub mod tx {
        use super::*;
        pub fn serialize<S: Serializer>(
            t: &Transaction,
            s: S,
        ) -> core::result::Result<S::Ok, S::Error> {
            s.serialize_str(&hex::encode(t.to_bytes()))
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> core::result::Result<Transaction, D::Error> {
            let s = String::deserialize(d)?;
            let b = hex::decode(s).map_err(D::Error::custom)?;
            Transaction::from_bytes(&b).map_err(D::Error::custom)
        }
    }

    pub mod hash_opt {
        use super::*;
        pub fn serialize<S: Serializer>(
            h: &Option<Hash32>,
            s: S,
        ) -> core::result::Result<S::Ok, S::Error> {
            match h {
                Some(h) => s.serialize_some(&hex::encode(h)),
                None => s.serialize_none(),
            }
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> core::result::Result<Option<Hash32>, D::Error> {
            match Option::<String>::deserialize(d)? {
                None => Ok(None),
                Some(s) => hex::decode(s)
                    .ok()
                    .and_then(|b| b.try_into().ok())
                    .map(Some)
                    .ok_or_else(|| D::Error::custom("malformed hash")),
            }
        }
    }

    /// The output map is stored as a list; the key is in every entry.
    pub mod output_map {
        use super::*;
        pub fn serialize<S: Serializer>(
            m: &BTreeMap<OutPoint, OwnedOutput>,
            s: S,
        ) -> core::result::Result<S::Ok, S::Error> {
            s.collect_seq(m.values())
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> core::result::Result<BTreeMap<OutPoint, OwnedOutput>, D::Error> {
            let v = Vec::<OwnedOutput>::deserialize(d)?;
            let n = v.len();
            let m: BTreeMap<OutPoint, OwnedOutput> =
                v.into_iter().map(|o| (o.outpoint, o)).collect();
            if m.len() != n {
                return Err(D::Error::custom("duplicate output"));
            }
            Ok(m)
        }
    }
}

/// One derived key: its path and what identifies its public half. The
/// secret half is never stored; it is derived again from the phrase when it
/// is needed, and so is the public key bundle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEntry {
    pub path: KeyPath,
    /// `H("Qubiqoin/keybundle/v1", KeyBundle)`.
    #[serde(with = "hex::serde")]
    pub key_id: Hash32,
    /// Commitment of the single-owner policy of this key: what its address
    /// encodes.
    #[serde(with = "hex::serde")]
    pub commitment: Hash32,
    /// The 2,657-byte public key bundle, in the value [`crate::Wallet::key`]
    /// returns. It is empty in every entry of the wallet's key cache
    /// ([`WalletState::keys`]) and in a watch-only wallet, which is given
    /// key ids only: a wallet with hundreds of thousands of addresses would
    /// otherwise hold (and write) gigabytes that follow from the phrase.
    /// [`crate::Wallet::public_bundle`] derives it when it is needed.
    #[serde(default, with = "hex::serde")]
    pub bundle: Vec<u8>,
    /// An output to this key was seen in a block.
    pub used: bool,
    /// The wallet handed this key out (as an address, as change, as the
    /// owner of a name or as a contract key).
    pub issued: bool,
}

/// Why an output is in the wallet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    /// The single-owner policy of one of the wallet's keys.
    Key(KeyPath),
    /// A contract the wallet knows by its descriptor.
    Contract {
        #[serde(with = "hex::serde")]
        commitment: Hash32,
    },
    /// A commitment the wallet only watches.
    Watch,
}

/// The block and transaction that spent an output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spent {
    pub height: u64,
    #[serde(with = "hex::serde")]
    pub txid: Hash32,
}

/// What the wallet knows about the name record a NAME output holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameMeta {
    pub registered: u64,
    pub expiry: u64,
    /// True when both values follow from blocks this wallet verified; false
    /// when they were taken from the chain source.
    pub from_scan: bool,
}

/// An output the wallet owns, shares or watches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedOutput {
    #[serde(with = "ser::outpoint")]
    pub outpoint: OutPoint,
    #[serde(with = "ser::txout")]
    pub output: TxOut,
    /// Height of the block that created it.
    pub height: u64,
    /// A reward payout (spendable after the maturity period).
    pub reward: bool,
    pub owner: Owner,
    #[serde(default)]
    pub spent: Option<Spent>,
    /// For a NAME output: the record it holds, if known.
    #[serde(default)]
    pub name: Option<NameMeta>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryKind {
    /// Outputs to the wallet, none of its own spent.
    Received,
    /// The wallet spent outputs and paid someone else.
    Sent,
    /// The wallet spent outputs and every output came back to it.
    Internal,
    /// A reward payout.
    Mined,
    /// A transaction with a Q-ID output of the wallet.
    Name,
    /// A transaction that funds or spends a contract.
    Contract,
}

/// One confirmed transaction (or reward payout) that touched the wallet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    #[serde(with = "hex::serde")]
    pub txid: Hash32,
    pub height: u64,
    /// Timestamp of the block.
    pub time: u64,
    pub kind: HistoryKind,
    /// Value of the outputs that belong to the wallet.
    pub received: u64,
    /// Value of the wallet's outputs it spent.
    pub spent: u64,
    /// The fee, known when every input was the wallet's.
    pub fee: Option<u64>,
    /// Addresses paid that are not the wallet's.
    pub recipients: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PendingStatus {
    /// Handed to the network, not seen in a block.
    Broadcast,
    Confirmed {
        height: u64,
    },
    /// A different transaction spending one of its inputs was confirmed.
    Conflicted {
        height: u64,
    },
    /// The wallet replaced it with a transaction paying a higher fee.
    Replaced {
        #[serde(with = "hex::serde")]
        by: Hash32,
    },
}

/// A transaction this wallet signed and broadcast.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingTx {
    #[serde(with = "hex::serde")]
    pub txid: Hash32,
    #[serde(with = "ser::tx")]
    pub tx: Transaction,
    pub fee: u64,
    /// Height of the wallet's view when it was broadcast.
    pub submitted_height: u64,
    pub status: PendingStatus,
    /// The transaction this one replaced, if it is a fee bump.
    #[serde(default, with = "ser::hash_opt")]
    pub replaces: Option<Hash32>,
}

/// One of the wallet's keys inside a contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnKey {
    #[serde(with = "hex::serde")]
    pub key_id: Hash32,
    pub path: KeyPath,
}

/// A contract the wallet takes part in or watches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractRecord {
    /// The canonical descriptor, with its checksum.
    pub descriptor: String,
    /// The canonical policy bytes.
    #[serde(with = "hex::serde")]
    pub policy: Vec<u8>,
    #[serde(with = "hex::serde")]
    pub commitment: Hash32,
    pub label: String,
    /// The keys of the policy that are this wallet's.
    pub own_keys: Vec<OwnKey>,
    /// The user confirmed that the descriptor is backed up outside the
    /// wallet file. A contract is not recoverable from the phrase alone.
    pub backup_confirmed: bool,
    pub created_height: u64,
    /// Public key bundles of other participants, where known (hex).
    #[serde(default)]
    pub known_bundles: Vec<String>,
}

/// A name pre-commitment this wallet made. Its salt is in the secret part
/// of the file under `commit_hash`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameCommit {
    pub name: String,
    #[serde(with = "hex::serde")]
    pub commit_hash: Hash32,
    /// The key that will own the name.
    pub owner: KeyPath,
    #[serde(with = "hex::serde")]
    pub owner_commitment: Hash32,
    /// The NAME_COMMIT output. The pre-commitment is open for as long as
    /// this output is unspent.
    #[serde(with = "ser::outpoint")]
    pub outpoint: OutPoint,
    /// What the name will resolve to: the pre-commitment binds it
    /// (consensus section 9.3). `None`: the owner's own address.
    #[serde(default, with = "ser::hash_opt")]
    pub target: Option<Hash32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub label: String,
    /// A Bech32m address.
    pub address: String,
    /// The Q-ID name the contact was saved under, if any.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// A commitment the wallet watches without holding a key for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchEntry {
    #[serde(with = "hex::serde")]
    pub commitment: Hash32,
    pub label: String,
}

/// A partially signed transaction kept until it is complete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PsqtSession {
    /// The txid of the unsigned transaction (hex).
    pub id: String,
    pub label: String,
    /// The PSQT in its Base64 text form.
    pub psqt: String,
    pub updated_height: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Address gap limit of the receive and change chains.
    pub gap_limit: u32,
    /// The most a transaction may pay in fees beyond a consensus name fee,
    /// in qubit, unless a request states its own ceiling.
    pub fee_ceiling: u64,
    /// Value put into NAME outputs, in qubit.
    pub name_value: u64,
    pub guard: GuardSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gap_limit: DEFAULT_GAP_LIMIT,
            fee_ceiling: qubiqoin_core::emission::COIN,
            name_value: 1_000_000,
            guard: GuardSettings::default(),
        }
    }
}

/// A block the wallet has seen: enough to recognise a reorganisation and to
/// compute the median time past.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentBlock {
    pub height: u64,
    #[serde(with = "hex::serde")]
    pub hash: Hash32,
    pub time: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanState {
    /// The next height to scan.
    pub next_height: u64,
    /// The last blocks seen, ascending and contiguous, ending at
    /// `next_height - 1`; at most [`REORG_WINDOW`].
    pub recent: Vec<RecentBlock>,
    /// The source's genesis block was compared with this network's.
    pub genesis_checked: bool,
    /// A pass from the birthday reached the tip without adding a key, with
    /// the phrase in memory ([`crate::wallet::Wallet::sync`]). Until then
    /// every pass that adds keys is followed by another from the birthday.
    #[serde(default)]
    pub first_scan_done: bool,
    /// How many keys the wallet had when the current pass from the
    /// birthday began; zero once the first scan is done.
    #[serde(default)]
    pub first_scan_keys: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletState {
    pub schema: u32,
    pub network: Network,
    pub account: u32,
    #[serde(with = "hex::serde")]
    pub wallet_id: Hash32,
    /// The keys depend on a passphrase that is not stored.
    pub uses_passphrase: bool,
    /// The wallet was made from a list of key ids and holds no phrase.
    pub watch_only: bool,
    /// The first height the wallet scans.
    pub birthday: u64,
    /// The cache of derived keys, ascending by path. It is written to the
    /// wallet file as the binary key table, not as part of the JSON (see
    /// the module documentation): serializing a `WalletState` leaves it
    /// out.
    #[serde(default, skip_serializing)]
    pub keys: Vec<KeyEntry>,
    /// Labels by address.
    pub labels: BTreeMap<String, String>,
    pub address_book: Vec<Contact>,
    #[serde(with = "ser::output_map")]
    pub outputs: BTreeMap<OutPoint, OwnedOutput>,
    pub history: Vec<HistoryEntry>,
    pub name_commits: Vec<NameCommit>,
    pub pending: Vec<PendingTx>,
    pub contracts: Vec<ContractRecord>,
    pub watch: Vec<WatchEntry>,
    pub psqt_sessions: Vec<PsqtSession>,
    pub settings: Settings,
    pub scan: ScanState,
    /// Addresses this wallet has paid.
    pub paid_addresses: BTreeSet<String>,
    /// Q-ID names this wallet has paid.
    pub paid_names: BTreeSet<String>,
}

/// The secret part of the wallet file. Wiped on drop; prints nothing.
#[derive(Clone, Default)]
pub(crate) struct Secrets {
    pub entropy: Option<Zeroizing<[u8; ENTROPY_LEN]>>,
    /// 32-byte secrets by public identifier: the salt of a name
    /// pre-commitment under its `commit_hash`, the preimage of a hash lock
    /// under the lock.
    pub items: BTreeMap<Hash32, Zeroizing<[u8; 32]>>,
}

impl core::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Secrets(<redacted>, phrase: {}, items: {})",
            self.entropy.is_some(),
            self.items.len()
        )
    }
}

/// The layout this software writes.
const LAYOUT: u8 = 2;
/// The layout of the first version: no key table, keys inside the JSON.
const LAYOUT_KEYS_IN_JSON: u8 = 1;
const MAX_SECRET_ITEMS: usize = 1_000_000;
/// Bytes of one record of the key table.
pub const KEY_RECORD_BYTES: usize = 4 + 1 + 4 + 32 + 1;
const KEY_FLAG_USED: u8 = 1;
const KEY_FLAG_ISSUED: u8 = 2;

/// Encodes the plaintext of a wallet file.
pub(crate) fn encode_plaintext(
    state: &WalletState,
    secrets: &Secrets,
) -> Result<Zeroizing<Vec<u8>>> {
    let too_large = || WalletError::File("the wallet state is too large to be written".into());
    let json = serde_json::to_vec(state)
        .map_err(|_| WalletError::File("could not encode the wallet state".into()))?;
    let json_len = u32::try_from(json.len()).map_err(|_| too_large())?;
    let n_keys = u32::try_from(state.keys.len()).map_err(|_| too_large())?;
    let secret_len = 1
        + 1
        + if secrets.entropy.is_some() {
            ENTROPY_LEN
        } else {
            0
        }
        + 4
        + 64 * secrets.items.len();
    let table_len = KEY_RECORD_BYTES
        .checked_mul(state.keys.len())
        .ok_or_else(too_large)?;
    // Exactly the final size: the buffer never moves while it is filled.
    let mut w = Zeroizing::new(Vec::with_capacity(
        secret_len + 4 + json.len() + 4 + table_len,
    ));
    w.push(LAYOUT);
    match &secrets.entropy {
        Some(e) => {
            w.push(1);
            w.extend_from_slice(e.as_ref());
        }
        None => w.push(0),
    }
    w.extend_from_slice(&(secrets.items.len() as u32).to_le_bytes());
    for (id, value) in &secrets.items {
        w.extend_from_slice(id);
        w.extend_from_slice(value.as_ref());
    }
    w.extend_from_slice(&json_len.to_le_bytes());
    w.extend_from_slice(&json);
    w.extend_from_slice(&n_keys.to_le_bytes());
    // The table is ascending by path, whatever order the cache is in.
    let mut keys: Vec<&KeyEntry> = state.keys.iter().collect();
    if !keys.is_sorted_by_key(|k| k.path) {
        keys.sort_by_key(|k| k.path);
    }
    for k in keys {
        w.extend_from_slice(&k.path.account.to_le_bytes());
        w.push(k.path.purpose.code());
        w.extend_from_slice(&k.path.index.to_le_bytes());
        w.extend_from_slice(&k.key_id);
        w.push(u8::from(k.used) * KEY_FLAG_USED + u8::from(k.issued) * KEY_FLAG_ISSUED);
    }
    Ok(w)
}

/// Decodes the plaintext of a wallet file.
pub(crate) fn decode_plaintext(bytes: &[u8]) -> Result<(WalletState, Secrets)> {
    let bad = |_| WalletError::File("malformed wallet content".into());
    let malformed = || WalletError::File("malformed wallet content".into());
    let mut r = Reader::new(bytes);
    let layout = r.u8().map_err(bad)?;
    if layout != LAYOUT && layout != LAYOUT_KEYS_IN_JSON {
        return Err(WalletError::File("unsupported wallet layout".into()));
    }
    let entropy = match r.u8().map_err(bad)? {
        0 => None,
        1 => {
            let mut e = Zeroizing::new([0u8; ENTROPY_LEN]);
            e.copy_from_slice(r.take(ENTROPY_LEN).map_err(bad)?);
            Some(e)
        }
        _ => return Err(malformed()),
    };
    let n = r.u32().map_err(bad)? as usize;
    if n > MAX_SECRET_ITEMS || r.remaining() / 64 < n {
        return Err(malformed());
    }
    let mut items = BTreeMap::new();
    for _ in 0..n {
        let id: Hash32 = r.array().map_err(bad)?;
        let mut value = Zeroizing::new([0u8; 32]);
        value.copy_from_slice(r.take(32).map_err(bad)?);
        if items.insert(id, value).is_some() {
            return Err(malformed());
        }
    }
    let json_len = r.u32().map_err(bad)? as usize;
    if layout == LAYOUT_KEYS_IN_JSON && json_len != r.remaining() {
        return Err(malformed());
    }
    let json = r.take(json_len).map_err(bad)?;
    let mut state: WalletState = serde_json::from_slice(json).map_err(|_| malformed())?;
    if state.schema != STATE_SCHEMA {
        return Err(WalletError::File("unsupported wallet state version".into()));
    }
    if state.watch_only != entropy.is_none() {
        return Err(malformed());
    }
    if layout == LAYOUT_KEYS_IN_JSON {
        // The first layout kept every public key bundle. It follows from
        // the phrase and is not carried along.
        for k in state.keys.iter_mut() {
            k.bundle = Vec::new();
        }
        state.keys.sort_by_key(|k| k.path);
        if state.keys.windows(2).any(|w| w[0].path == w[1].path) {
            return Err(malformed());
        }
    } else {
        if !state.keys.is_empty() {
            return Err(malformed());
        }
        let n_keys = r.u32().map_err(bad)? as usize;
        if r.remaining() != n_keys.checked_mul(KEY_RECORD_BYTES).ok_or_else(malformed)? {
            return Err(malformed());
        }
        let mut keys: Vec<KeyEntry> = Vec::with_capacity(n_keys);
        for _ in 0..n_keys {
            let path = read_path(&mut r).map_err(|_| malformed())?;
            let key_id: Hash32 = r.array().map_err(bad)?;
            let flags = r.u8().map_err(bad)?;
            if flags & !(KEY_FLAG_USED | KEY_FLAG_ISSUED) != 0
                || keys.last().is_some_and(|last| last.path >= path)
            {
                return Err(malformed());
            }
            keys.push(KeyEntry {
                path,
                key_id,
                commitment: Policy::single(key_id)
                    .map_err(|_| malformed())?
                    .commitment(),
                bundle: Vec::new(),
                used: flags & KEY_FLAG_USED != 0,
                issued: flags & KEY_FLAG_ISSUED != 0,
            });
        }
        state.keys = keys;
    }
    Ok((state, Secrets { entropy, items }))
}

/// Canonical binary form of a key path: `account u32 || purpose u8 || index u32`.
pub(crate) fn write_path(w: &mut Writer, p: &KeyPath) {
    w.u32(p.account).u8(p.purpose.code()).u32(p.index);
}

pub(crate) fn read_path(r: &mut Reader) -> core::result::Result<KeyPath, &'static str> {
    let account = r.u32().map_err(|_| "truncated key path")?;
    let purpose = crate::keys::Purpose::from_code(r.u8().map_err(|_| "truncated key path")?)
        .ok_or("unknown key purpose")?;
    let index = r.u32().map_err(|_| "truncated key path")?;
    Ok(KeyPath {
        account,
        purpose,
        index,
    })
}
