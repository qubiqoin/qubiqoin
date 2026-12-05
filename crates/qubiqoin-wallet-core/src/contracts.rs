//! Contracts in the wallet: descriptors, spend paths, funding, spending and
//! the recovery bundle (`docs/spec/descriptors-and-recovery.md`).
//!
//! A contract (multisig, time lock, inheritance, escrow, hash time lock) is
//! not recoverable from the recovery phrase alone: the phrase gives back
//! the wallet's keys, but an output under a contract is found and spent
//! only with the contract's policy, which contains other people's keys and
//! lock values. The wallet therefore
//!
//! * refuses to fund a contract until the user confirmed that its
//!   descriptor is backed up outside the wallet file;
//! * refuses to fund a policy it cannot parse, or one in which it holds no
//!   key (it could never spend what it paid in);
//! * exports a recovery bundle with everything the phrase does not give.

use crate::descriptor::{self, Descriptor, SpendContext, SpendPath, spend_paths};
use crate::error::{Result, WalletError, invalid, refused};
use crate::file::{FileKey, RECOVERY_MAGIC};
use crate::keys::{KeyPath, Purpose, os_random};
use crate::psqt::KeyHint;
use crate::send::{InputSpec, Plan, PlanSpec};
use crate::state::{Contact, ContractRecord, NameCommit, OwnKey, OwnedOutput, Owner, WatchEntry};
use crate::wallet::Wallet;
use qubiqoin_core::codec::Reader;
use qubiqoin_core::policy::{Policy, policy_commitment};
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::sha256;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_crypto::pqdual::KeyBundle;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

/// A key of this wallet to give to the other participants of a contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractKey {
    pub path: KeyPath,
    /// What goes into the descriptor.
    pub key_id: Hash32,
    /// The public key bundle (2,657 bytes), for participants who want to
    /// check the key id.
    pub bundle: Vec<u8>,
}

/// What [`Wallet::import_recovery_bundle`] brought back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub contracts: usize,
    /// Contracts of the bundle in which this wallet holds no key (they are
    /// watched only).
    pub contracts_without_key: usize,
    pub name_commits: usize,
    pub secrets: usize,
    pub labels: usize,
    /// The height the wallet will scan again from, if it has to.
    pub rescan_from: Option<u64>,
}

const BUNDLE_VERSION: u32 = 1;
const MAX_BUNDLE_SECRETS: usize = 1_000_000;

/// The part of a recovery bundle that is not key material.
#[derive(Serialize, Deserialize)]
struct BundleContent {
    version: u32,
    network: Network,
    account: u32,
    #[serde(with = "hex::serde")]
    wallet_id: Hash32,
    /// Height of the wallet's view when the bundle was made.
    height: u64,
    contracts: Vec<ContractRecord>,
    labels: BTreeMap<String, String>,
    address_book: Vec<Contact>,
    name_commits: Vec<NameCommit>,
    watch: Vec<WatchEntry>,
}

impl Wallet {
    // ---- Keys and descriptors ----

    /// A fresh key of this wallet for a contract. The key is taken from
    /// the receive chain and is not handed out again as an address.
    pub fn new_contract_key(&mut self) -> Result<ContractKey> {
        let key = self.issue_next(Purpose::Receive)?;
        Ok(ContractKey {
            path: key.path,
            key_id: key.key_id,
            bundle: self.public_bundle(&key.path).unwrap_or_default(),
        })
    }

    /// The contracts the wallet knows.
    pub fn contracts(&self) -> &[ContractRecord] {
        &self.state.contracts
    }

    pub(crate) fn contract(&self, commitment: &Hash32) -> Result<&ContractRecord> {
        self.state
            .contracts
            .iter()
            .find(|c| c.commitment == *commitment)
            .ok_or_else(|| WalletError::Descriptor("the wallet does not know this contract".into()))
    }

    /// The keys of `policy` that are in this wallet's cache.
    fn own_keys_of(&self, policy: &Policy) -> Vec<OwnKey> {
        let mut keys: Vec<OwnKey> = policy
            .branches()
            .iter()
            .flat_map(|b| b.keys.iter())
            .filter_map(|k| {
                self.key_ids.get(k).map(|path| OwnKey {
                    key_id: *k,
                    path: *path,
                })
            })
            .collect();
        keys.sort_by_key(|k| k.path);
        keys.dedup();
        keys
    }

    /// Adds a contract from its descriptor and returns its commitment (the
    /// address is `Address::new(network, commitment)`).
    ///
    /// The wallet finds its own keys in the descriptor by itself. A wallet
    /// without any of them (or a watch-only wallet) sees the contract's
    /// outputs and cannot sign for them.
    ///
    /// `scan_from`: the height from which the contract may already hold
    /// coins. `None` for a contract that is new; with a height the wallet
    /// scans again from there at the next sync.
    pub fn import_descriptor(
        &mut self,
        text: &str,
        label: &str,
        scan_from: Option<u64>,
    ) -> Result<Hash32> {
        let (network, d) = descriptor::parse(text.trim())?;
        if network != self.state.network {
            return Err(WalletError::Descriptor(
                "the descriptor is for another network".into(),
            ));
        }
        let policy = d.policy()?;
        let commitment = policy.commitment();
        let own_keys = self.own_keys_of(&policy);
        for k in &own_keys {
            self.mark_issued(&k.path);
        }
        if let Some(existing) = self
            .state
            .contracts
            .iter_mut()
            .find(|c| c.commitment == commitment)
        {
            if !label.is_empty() {
                existing.label = label.to_string();
            }
            existing.own_keys = own_keys;
            return Ok(commitment);
        }
        self.state.contracts.push(ContractRecord {
            descriptor: d.encode(network),
            policy: policy.encode(),
            commitment,
            label: label.to_string(),
            own_keys,
            backup_confirmed: false,
            created_height: scan_from.unwrap_or(self.next_height()),
            known_bundles: Vec::new(),
        });
        self.rebuild_index();
        if let Some(height) = scan_from
            && height < self.next_height()
        {
            self.rescan_from(height);
        }
        Ok(commitment)
    }

    /// The canonical descriptor of a contract, to write down or hand to
    /// the other participants.
    pub fn export_descriptor(&self, commitment: &Hash32) -> Result<String> {
        Ok(self.contract(commitment)?.descriptor.clone())
    }

    /// The template view of a contract.
    pub fn contract_descriptor(&self, commitment: &Hash32) -> Result<Descriptor> {
        Ok(descriptor::parse(&self.contract(commitment)?.descriptor)?.1)
    }

    /// Records that the user has the contract's descriptor (or a recovery
    /// bundle that contains it) stored outside the wallet file. Without
    /// this the wallet does not pay into the contract.
    pub fn confirm_descriptor_backup(&mut self, commitment: &Hash32) -> Result<()> {
        match self
            .state
            .contracts
            .iter_mut()
            .find(|c| c.commitment == *commitment)
        {
            Some(c) => {
                c.backup_confirmed = true;
                Ok(())
            }
            None => Err(WalletError::Descriptor(
                "the wallet does not know this contract".into(),
            )),
        }
    }

    /// Remembers the public key bundle of another participant after
    /// checking that it is one of the contract's keys.
    pub fn add_known_bundle(&mut self, commitment: &Hash32, bundle: &[u8]) -> Result<()> {
        let key_id = KeyBundle::from_bytes(bundle)
            .map_err(|_| WalletError::Invalid("malformed key bundle".into()))?
            .key_id();
        let record = self.contract(commitment)?;
        let policy = Policy::decode(&record.policy)?;
        if !policy.branches().iter().any(|b| b.keys.contains(&key_id)) {
            return invalid("the key bundle is not a key of this contract");
        }
        let text = hex::encode(bundle);
        if let Some(c) = self
            .state
            .contracts
            .iter_mut()
            .find(|c| c.commitment == *commitment)
            && !c.known_bundles.contains(&text)
        {
            c.known_bundles.push(text);
        }
        Ok(())
    }

    /// The unspent outputs of a contract.
    pub fn contract_outputs(&self, commitment: &Hash32) -> Vec<&OwnedOutput> {
        self.state
            .outputs
            .values()
            .filter(|o| {
                o.spent.is_none()
                    && o.owner
                        == Owner::Contract {
                            commitment: *commitment,
                        }
            })
            .collect()
    }

    /// The branches of a contract as ways to spend in the next block: which
    /// this wallet can use now and what is missing for the others. With
    /// `outpoint` the relative lock of that output is taken into account.
    pub fn spend_paths(
        &self,
        commitment: &Hash32,
        outpoint: Option<&OutPoint>,
    ) -> Result<Vec<SpendPath>> {
        let record = self.contract(commitment)?;
        let policy = Policy::decode(&record.policy)?;
        let created_height = match outpoint {
            Some(o) => match self.state.outputs.get(o) {
                Some(out) => Some(out.height),
                None => return invalid("the wallet does not know this output"),
            },
            None => None,
        };
        let ctx = SpendContext {
            height: self.next_height(),
            mtp: self.median_time_past(),
            created_height,
        };
        let can_sign = !self.state.watch_only;
        let own = |k: &Hash32| can_sign && record.own_keys.iter().any(|o| o.key_id == *k);
        let knows = |lock: &Hash32| self.secrets.items.contains_key(lock);
        Ok(spend_paths(&policy, &own, &knows, &ctx))
    }

    // ---- Funding ----

    /// Whether the wallet may pay into the contract with this commitment.
    pub(crate) fn check_fundable(&self, commitment: &Hash32) -> Result<()> {
        let Ok(record) = self.contract(commitment) else {
            return refused("the wallet does not know the policy behind this contract address");
        };
        if Policy::decode(&record.policy).is_err() {
            return refused("the policy of the contract cannot be parsed");
        }
        if record.own_keys.is_empty() || self.state.watch_only {
            return refused(
                "this wallet holds no key in any branch of the contract: it could never spend what it pays in",
            );
        }
        if !record.backup_confirmed {
            return refused(
                "confirm first that the contract's descriptor is backed up: the recovery phrase alone does not bring a contract back",
            );
        }
        Ok(())
    }

    /// Plans a payment of `amount` into a contract the wallet knows.
    /// Refused unless the policy parses, the wallet holds a key in at least
    /// one branch, and the descriptor backup was confirmed.
    pub fn fund_contract(
        &mut self,
        commitment: &Hash32,
        amount: u64,
        fee_rate: u64,
    ) -> Result<Plan> {
        self.check_fundable(commitment)?;
        self.plan(PlanSpec::pay(
            vec![TxOut::Pay {
                value: amount,
                commitment: *commitment,
            }],
            fee_rate,
        ))
    }

    /// As [`Wallet::fund_contract`], for a policy given as bytes. Bytes
    /// that are not a canonical policy are refused, and so is a policy the
    /// wallet has no descriptor for.
    pub fn fund_policy(&mut self, policy: &[u8], amount: u64, fee_rate: u64) -> Result<Plan> {
        if Policy::decode(policy).is_err() {
            return refused(
                "the policy cannot be parsed: the wallet does not pay to conditions it does not understand",
            );
        }
        self.fund_contract(&policy_commitment(policy), amount, fee_rate)
    }

    // ---- Spending ----

    /// Plans the spend of one contract output through `branch`, paying
    /// everything but the fee to `destination`.
    ///
    /// The plan can be made before a lock of the branch has opened (to
    /// collect signatures in advance); the dry run and the network accept
    /// the transaction only once the branch can be spent.
    pub fn plan_contract_spend(
        &mut self,
        outpoint: &OutPoint,
        branch: u8,
        destination: Hash32,
        fee_rate: u64,
    ) -> Result<Plan> {
        let Some(o) = self
            .state
            .outputs
            .get(outpoint)
            .filter(|o| o.spent.is_none())
        else {
            return invalid("the wallet knows no unspent output with this outpoint");
        };
        let Owner::Contract { commitment } = o.owner else {
            return invalid("the output is not held by a contract");
        };
        let record = self.contract(&commitment)?;
        let policy = Policy::decode(&record.policy)?;
        let Some(b) = policy.branch(branch) else {
            return invalid("the policy has no such branch");
        };
        let hints: Vec<KeyHint> = b
            .keys
            .iter()
            .enumerate()
            .filter_map(|(i, k)| {
                let own = record.own_keys.iter().find(|o| o.key_id == *k)?;
                Some(KeyHint {
                    key_index: u8::try_from(i).ok()?,
                    path: own.path,
                })
            })
            .collect();
        let preimage = b
            .hashlock
            .and_then(|lock| self.secrets.items.get(&lock))
            .map(|p| **p);
        let input = InputSpec {
            outpoint: *outpoint,
            spent: o.output.clone(),
            spent_height: o.height,
            reward: o.reward,
            policy: record.policy.clone(),
            branch,
            preimage,
            sighash: SighashFlag::All,
            hints,
            auths: Vec::new(),
            assumed_witness_len: 0,
        };
        self.plan(PlanSpec {
            required: vec![input],
            fund_from_wallet: false,
            sweep_into: Some(0),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: 0,
                    commitment: destination,
                }],
                fee_rate,
            )
        })
    }

    // ---- Hash-lock secrets ----

    /// Makes a random 32-byte preimage, keeps it in the secret part of the
    /// wallet file and returns its hash lock (`SHA-256` of the preimage).
    pub fn new_hashlock(&mut self) -> Result<Hash32> {
        let mut preimage = Zeroizing::new([0u8; 32]);
        os_random(preimage.as_mut())?;
        let lock = sha256(preimage.as_ref());
        self.secrets.items.insert(lock, preimage);
        Ok(lock)
    }

    /// Stores a preimage learned from a counterparty; returns its hash lock.
    pub fn add_preimage(&mut self, preimage: &[u8; 32]) -> Hash32 {
        let lock = sha256(preimage);
        self.secrets.items.insert(lock, Zeroizing::new(*preimage));
        lock
    }

    pub fn knows_preimage(&self, hashlock: &Hash32) -> bool {
        self.secrets.items.contains_key(hashlock)
    }

    /// The preimage of a hash lock, to reveal it to a counterparty.
    pub fn preimage(&self, hashlock: &Hash32) -> Option<Zeroizing<[u8; 32]>> {
        self.secrets.items.get(hashlock).cloned()
    }

    // ---- Recovery bundle ----

    /// Everything the recovery phrase does not give back, encrypted:
    /// contract descriptors and policy bytes with the paths of the wallet's
    /// own keys in them, known key bundles of other participants, labels,
    /// the address book, watched addresses, open name pre-commitments, and
    /// the secrets the wallet made itself (salts and hash-lock preimages).
    ///
    /// Without `password` the bundle is encrypted for the holder of the
    /// recovery phrase (and passphrase): phrase plus bundle restore the
    /// wallet completely. With `password` it has its own password.
    pub fn export_recovery_bundle(
        &self,
        password: Option<(&str, Argon2Params)>,
    ) -> Result<Vec<u8>> {
        let content = BundleContent {
            version: BUNDLE_VERSION,
            network: self.state.network,
            account: self.state.account,
            wallet_id: self.state.wallet_id,
            height: self.next_height().saturating_sub(1),
            contracts: self.state.contracts.clone(),
            labels: self.state.labels.clone(),
            address_book: self.state.address_book.clone(),
            name_commits: self.state.name_commits.clone(),
            watch: self.state.watch.clone(),
        };
        let json = serde_json::to_vec(&content)
            .map_err(|_| WalletError::File("could not encode the recovery bundle".into()))?;
        let items = &self.secrets.items;
        let mut plaintext = Zeroizing::new(Vec::with_capacity(4 + 64 * items.len() + json.len()));
        plaintext.extend_from_slice(&(items.len() as u32).to_le_bytes());
        for (id, value) in items {
            plaintext.extend_from_slice(id);
            plaintext.extend_from_slice(value.as_ref());
        }
        plaintext.extend_from_slice(&json);
        let key = match password {
            Some((pw, kdf)) => FileKey::from_password(pw, kdf)?,
            None => FileKey::from_seed(self.master()?)?,
        };
        key.seal(RECOVERY_MAGIC, &plaintext)
    }

    /// Reads a recovery bundle into this wallet. `password` is needed for
    /// a bundle that has its own password; a bundle made without one opens
    /// with this wallet's phrase.
    ///
    /// Nothing in the bundle is trusted blindly: every descriptor is
    /// parsed and must give the policy bytes and commitment stored with
    /// it, and a key is accepted as this wallet's only if deriving its
    /// path gives exactly that key id. If the bundle brings contracts, the
    /// wallet scans again from the earliest of them at the next sync.
    pub fn import_recovery_bundle(
        &mut self,
        bytes: &[u8],
        password: Option<&str>,
    ) -> Result<RecoveryReport> {
        let (_, plaintext) = if FileKey::needs_password(RECOVERY_MAGIC, bytes)? {
            let Some(password) = password else {
                return invalid("this recovery bundle needs its password");
            };
            FileKey::open_with_password(RECOVERY_MAGIC, bytes, password)?
        } else {
            FileKey::open_with_seed(RECOVERY_MAGIC, bytes, self.master()?)?
        };
        let malformed = || WalletError::File("malformed recovery bundle".into());
        let mut r = Reader::new(&plaintext);
        let n = r.u32().map_err(|_| malformed())? as usize;
        if n > MAX_BUNDLE_SECRETS || r.remaining() / 64 < n {
            return Err(malformed());
        }
        let mut secrets: Vec<(Hash32, Zeroizing<[u8; 32]>)> = Vec::with_capacity(n);
        for _ in 0..n {
            let id: Hash32 = r.array().map_err(|_| malformed())?;
            let mut value = Zeroizing::new([0u8; 32]);
            value.copy_from_slice(r.take(32).map_err(|_| malformed())?);
            secrets.push((id, value));
        }
        let json = r.take(r.remaining()).map_err(|_| malformed())?;
        let content: BundleContent = serde_json::from_slice(json).map_err(|_| malformed())?;
        if content.version != BUNDLE_VERSION {
            return Err(WalletError::File(
                "unsupported recovery bundle version".into(),
            ));
        }
        if content.network != self.state.network {
            return invalid("the recovery bundle is for another network");
        }

        let mut report = RecoveryReport::default();
        for (id, value) in secrets {
            if self.secrets.items.insert(id, value).is_none() {
                report.secrets += 1;
            }
        }
        let mut earliest: Option<u64> = None;
        for c in content.contracts {
            let (network, d) = descriptor::parse(&c.descriptor)?;
            let policy = d.policy()?;
            if network != self.state.network
                || policy.encode() != c.policy
                || policy.commitment() != c.commitment
            {
                return Err(malformed());
            }
            // The wallet's keys: by the stated path, if deriving it gives
            // the stated key, and whatever the cache finds.
            for k in &c.own_keys {
                if !self.state.watch_only
                    && k.path.account == self.state.account
                    && self.key_at(k.path).is_ok_and(|e| e.key_id == k.key_id)
                {
                    self.mark_issued(&k.path);
                }
            }
            let own_keys = self.own_keys_of(&policy);
            if own_keys.is_empty() {
                report.contracts_without_key += 1;
            }
            if self
                .state
                .contracts
                .iter()
                .any(|x| x.commitment == c.commitment)
            {
                continue;
            }
            earliest = Some(earliest.map_or(c.created_height, |e| e.min(c.created_height)));
            self.state.contracts.push(ContractRecord {
                own_keys,
                // The bundle is itself a backup of the descriptor.
                backup_confirmed: true,
                ..c
            });
            report.contracts += 1;
        }
        for (address, label) in content.labels {
            if let std::collections::btree_map::Entry::Vacant(slot) =
                self.state.labels.entry(address)
            {
                slot.insert(label);
                report.labels += 1;
            }
        }
        for contact in content.address_book {
            if !self
                .state
                .address_book
                .iter()
                .any(|c| c.address == contact.address)
            {
                self.add_contact(contact)?;
            }
        }
        for w in content.watch {
            if !self
                .state
                .watch
                .iter()
                .any(|x| x.commitment == w.commitment)
            {
                self.state.watch.push(w);
            }
        }
        for commit in content.name_commits {
            let known = self
                .state
                .name_commits
                .iter()
                .any(|c| c.commit_hash == commit.commit_hash);
            if !known
                && self
                    .key_at(commit.owner)
                    .is_ok_and(|k| k.commitment == commit.owner_commitment)
            {
                self.mark_issued(&commit.owner);
                self.state.name_commits.push(commit);
                report.name_commits += 1;
            }
        }
        self.rebuild_index();
        if let Some(height) = earliest
            && height < self.next_height()
        {
            self.rescan_from(height);
            report.rescan_from = Some(height);
        }
        Ok(report)
    }
}
