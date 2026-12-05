//! PSQT: partially signed QUBIQOIN transaction, version 1
//! (`docs/spec/psqt.md`).
//!
//! A PSQT carries an unsigned transaction together with everything a signer
//! needs to decide and to sign without access to the chain: for every input
//! the output it spends (value and commitment), the policy, the chosen
//! branch, the hash-lock preimage if there is one, and the authorizations
//! collected so far. It is bound to one network by `DOMAIN`.
//!
//! An authorization of PQ-DUAL-v1 is two signatures. A PSQT tracks the two
//! components of every participant **separately**: a participant counts as
//! complete only when both components are present and verify together.
//! There is no state in which one component stands in for an authorization.
//!
//! Operations: [`Psqt::create`], [`Psqt::inspect`], signing (the wallet's
//! `sign_psqt`, which ends in [`Psqt::add_signature`]), [`Psqt::combine`],
//! [`Psqt::finalize`] and [`Psqt::extract`]. `extract` is the only way to
//! get a transaction out of a PSQT and it works only after `finalize`
//! verified every authorization and ran the consensus checks of
//! `qubiqoin-core` on the whole transaction.
//!
//! Why a signer may trust the amounts it is shown: the signature hash
//! (consensus section 6.2) commits to the complete encoding of every spent
//! output (of this input alone with ANYONECANPAY). A PSQT that lies about a
//! value or a commitment makes the signer sign a message the chain will not
//! accept, so a lie cannot move funds; a signer that knows the output from
//! its own records additionally refuses to sign.

use crate::error::{Result, WalletError};
use crate::keys::KeyPath;
use crate::state::{read_path, write_path};
use crate::transfer::{base64_decode, base64_encode};
use qubiqoin_core::address::Address;
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::consensus::{StateView, TxContext, TxEffects, TxOverlay, Utxo, check_tx};
use qubiqoin_core::names::{NameRecord, name_fee};
use qubiqoin_core::params::{MAX_KEYS_PER_BRANCH, MAX_POLICY_BYTES, MAX_TX_BYTES};
use qubiqoin_core::policy::{Branch, Policy, policy_commitment};
use qubiqoin_core::reward::{Account, RewardView};
use qubiqoin_core::sighash::{SighashBase, SighashCache, SighashFlag};
use qubiqoin_core::tx::{AUTH_LEN, Auth, MIN_WITNESS_LEN, OutPoint, Transaction, TxOut, Witness};
use qubiqoin_core::{CoreError, Hash32, Network};
use qubiqoin_crypto::hash::sha256;
use qubiqoin_crypto::pqdual::{
    self, AuthSignatures, KEY_BUNDLE_LEN, KeyBundle, ML_SIG_LEN, SLH_SIG_LEN,
};

/// Magic of a PSQT: the ASCII letters `psqt` and the byte `0xff`.
pub const PSQT_MAGIC: &[u8; 5] = b"psqt\xff";
pub const PSQT_VERSION: u8 = 1;
/// Largest PSQT this software reads or writes.
pub const MAX_PSQT_BYTES: usize = 4 * 1024 * 1024;

fn err<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::Psqt(m.into()))
}

fn decode_err(e: CoreError) -> WalletError {
    WalletError::Psqt(format!("malformed: {e}"))
}

/// The signatures one participant has given for one input.
#[derive(Clone, PartialEq, Eq)]
pub struct PartialAuth {
    /// Index of the participant's key in the chosen branch.
    pub key_index: u8,
    /// The signature hash flag both components were made under.
    pub sighash_flag: u8,
    /// The participant's public key bundle.
    pub key_bundle: Box<[u8; KEY_BUNDLE_LEN]>,
    /// The ML-DSA-87 component, if collected.
    pub ml_sig: Option<Box<[u8; ML_SIG_LEN]>>,
    /// The SLH-DSA-SHAKE-256s component, if collected.
    pub slh_sig: Option<Box<[u8; SLH_SIG_LEN]>>,
}

impl core::fmt::Debug for PartialAuth {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "PartialAuth {{ key_index: {}, sighash_flag: {:#04x}, ml_sig: {}, slh_sig: {} }}",
            self.key_index,
            self.sighash_flag,
            self.ml_sig.is_some(),
            self.slh_sig.is_some()
        )
    }
}

impl PartialAuth {
    /// Both components are present. Whether they verify is decided by
    /// [`Psqt::inspect`] and [`Psqt::finalize`].
    pub fn has_both(&self) -> bool {
        self.ml_sig.is_some() && self.slh_sig.is_some()
    }
}

/// Tells a signer which of its keys a key of the branch is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyHint {
    pub key_index: u8,
    pub path: KeyPath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsqtInput {
    /// The output this input spends, as the creator saw it.
    pub spent: TxOut,
    /// Height of the block that created the spent output.
    pub spent_height: u64,
    /// The spent output is a reward payout.
    pub reward: bool,
    /// The signature hash flag signers are asked to use (`0x01` ALL unless a
    /// protocol needs otherwise).
    pub sighash: u8,
    /// The policy of the spent output. Empty while it is not known (an
    /// input that another party will fill in).
    pub policy: Vec<u8>,
    /// The branch this spend uses.
    pub branch: u8,
    /// The hash-lock preimage, once known.
    pub preimage: Option<[u8; 32]>,
    /// Derivation hints, ascending by key index.
    pub hints: Vec<KeyHint>,
    /// Collected signatures, ascending by key index, one entry per key.
    pub auths: Vec<PartialAuth>,
}

impl PsqtInput {
    /// An input with nothing collected yet, to be signed with ALL.
    pub fn new(spent: TxOut, spent_height: u64, reward: bool, policy: Vec<u8>, branch: u8) -> Self {
        Self {
            spent,
            spent_height,
            reward,
            sighash: SighashFlag::All.to_u8(),
            policy,
            branch,
            preimage: None,
            hints: Vec::new(),
            auths: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PsqtOutput {
    /// Says that the output pays the single-owner address of this key of
    /// the signer (its change, or a transfer to itself). A signer derives
    /// the key and compares; a hint that does not match is ignored.
    pub hint: Option<KeyPath>,
}

/// A partially signed transaction.
#[derive(Clone, Debug)]
pub struct Psqt {
    /// `DOMAIN` of the network the transaction is for.
    pub domain: Hash32,
    /// The transaction without witnesses.
    pub tx: Transaction,
    pub inputs: Vec<PsqtInput>,
    pub outputs: Vec<PsqtOutput>,
    /// Set by `finalize`; cleared by every change.
    finalized: Option<Transaction>,
}

impl PartialEq for Psqt {
    fn eq(&self, other: &Self) -> bool {
        self.domain == other.domain
            && self.tx == other.tx
            && self.inputs == other.inputs
            && self.outputs == other.outputs
    }
}
impl Eq for Psqt {}

/// The state of one participant's signatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerState {
    /// Both components are present and verify.
    Complete,
    /// Only the ML-DSA-87 component is present.
    MlDsaOnly,
    /// Only the SLH-DSA component is present.
    SlhDsaOnly,
    /// Both are present and the pair does not verify.
    Invalid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputSummary {
    pub outpoint: OutPoint,
    pub value: u64,
    /// Address of the spent output on the PSQT's network.
    pub address: Option<String>,
    pub reward: bool,
    pub spent_height: u64,
    pub policy_known: bool,
    pub branch: u8,
    /// Authorizations the branch needs (`k`); 0 while the policy is unknown.
    pub required: u8,
    /// Keys in the branch (`n`).
    pub keys: u8,
    pub signers: Vec<(u8, SignerState)>,
    /// Whether `required` participants are complete.
    pub complete: bool,
    pub sighash: u8,
    /// Lock conditions of the chosen branch.
    pub after_height: Option<u64>,
    pub after_time: Option<u64>,
    pub older: Option<u32>,
    pub needs_preimage: bool,
    pub has_preimage: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    Pay,
    Data,
    NameCommit,
    Name,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputSummary {
    pub index: usize,
    pub kind: OutputKind,
    pub value: u64,
    /// The destination address.
    pub address: Option<String>,
    /// The derivation hint the creator attached (unverified here; the
    /// wallet verifies it against its own keys).
    pub hint: Option<KeyPath>,
    /// For a NAME output: the name, the operation and the target address.
    pub name: Option<String>,
    pub name_op: Option<u8>,
    pub target: Option<String>,
    /// For a DATA output: its payload.
    pub data: Option<Vec<u8>>,
}

/// What an offline signer shows the user before signing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsqtSummary {
    /// The network whose `DOMAIN` the PSQT carries, if it is a known one.
    pub network: Option<Network>,
    pub txid: Hash32,
    pub inputs: Vec<InputSummary>,
    pub outputs: Vec<OutputSummary>,
    pub total_in: u64,
    pub total_out: u64,
    /// `total_in - total_out`. `None` while the outputs exceed the inputs
    /// (a transaction another party still has to fund).
    pub fee: Option<u64>,
    /// The part of the fee consensus demands for a name operation.
    pub name_fee: u64,
    /// Size of the final transaction, once every policy is known.
    pub final_size: Option<usize>,
    /// Every input has its required complete authorizations.
    pub complete: bool,
}

/// Serialized length of a witness with a policy of `policy_len` bytes, `k`
/// authorizations and, if `preimage`, a hash-lock preimage. Sizes are fixed
/// by consensus, so the size of a transaction is known before it is signed.
pub fn witness_len(policy_len: usize, k: usize, preimage: bool) -> usize {
    MIN_WITNESS_LEN + policy_len + if preimage { 32 } else { 0 } + AUTH_LEN * k
}

fn flag_ok(flag: u8, input: usize, n_out: usize) -> bool {
    match SighashFlag::from_u8(flag) {
        Some(f) => f.base() != SighashBase::Single || input < n_out,
        None => false,
    }
}

impl Psqt {
    /// A PSQT for `tx` (whose witnesses must be empty). Fails unless
    /// everything is consistent: see [`Psqt::check`].
    pub fn create(
        domain: Hash32,
        tx: Transaction,
        inputs: Vec<PsqtInput>,
        outputs: Vec<PsqtOutput>,
    ) -> Result<Self> {
        let p = Self {
            domain,
            tx,
            inputs,
            outputs,
            finalized: None,
        };
        p.check()?;
        Ok(p)
    }

    /// The txid of the transaction (it does not cover witnesses, so it is
    /// known from the start).
    pub fn txid(&self) -> Hash32 {
        self.tx.txid()
    }

    /// The spent output of every input, in input order.
    pub fn spent_outputs(&self) -> Vec<TxOut> {
        self.inputs.iter().map(|i| i.spent.clone()).collect()
    }

    fn branch_of(input: &PsqtInput) -> Result<Option<Branch>> {
        if input.policy.is_empty() {
            return Ok(None);
        }
        let policy = Policy::decode(&input.policy).map_err(decode_err)?;
        match policy.branch(input.branch) {
            Some(b) => Ok(Some(b.clone())),
            None => err("an input selects a branch its policy does not have"),
        }
    }

    /// Checks that the PSQT is well formed: the transaction obeys the
    /// bounds of consensus section 5; there is one entry per input and
    /// output; every spent output is spendable; a known policy is canonical
    /// and hashes to the commitment of the spent output; the branch exists;
    /// a preimage opens the branch's hash lock; hints and signatures are in
    /// order, belong to keys of the branch and carry the key bundle the
    /// policy names. Signatures themselves are verified by `inspect` and
    /// `finalize`.
    pub fn check(&self) -> Result<()> {
        if !self.tx.witnesses.is_empty() {
            return err("the transaction of a PSQT carries no witnesses");
        }
        let mut probe = self.tx.clone();
        probe.witnesses = vec![
            Witness {
                policy: Vec::new(),
                branch: 0,
                preimage: None,
                auths: Vec::new(),
            };
            probe.inputs.len()
        ];
        probe.check_bounds().map_err(decode_err)?;
        if self.inputs.len() != self.tx.inputs.len() || self.outputs.len() != self.tx.outputs.len()
        {
            return err("one entry per input and per output is required");
        }
        let n_out = self.tx.outputs.len();
        for (i, input) in self.inputs.iter().enumerate() {
            let Some(commitment) = input.spent.commitment() else {
                return err(format!("input {i} spends an unspendable output"));
            };
            TxOut::from_bytes(&input.spent.to_bytes()).map_err(decode_err)?;
            if !flag_ok(input.sighash, i, n_out) {
                return err(format!("input {i} asks for an invalid signature hash flag"));
            }
            let Some(branch) = Self::branch_of(input)? else {
                if input.branch != 0
                    || input.preimage.is_some()
                    || !input.hints.is_empty()
                    || !input.auths.is_empty()
                {
                    return err(format!("input {i} has data but no policy"));
                }
                continue;
            };
            if policy_commitment(&input.policy) != *commitment {
                return err(format!(
                    "the policy of input {i} is not the one its spent output commits to"
                ));
            }
            match (&branch.hashlock, &input.preimage) {
                (Some(lock), Some(p)) if sha256(p) != *lock => {
                    return err(format!(
                        "the preimage of input {i} does not open its hash lock"
                    ));
                }
                (None, Some(_)) => {
                    return err(format!(
                        "input {i} has a preimage but its branch has no hash lock"
                    ));
                }
                _ => {}
            }
            let mut last: Option<u8> = None;
            for h in &input.hints {
                if last.is_some_and(|l| h.key_index <= l)
                    || h.key_index as usize >= branch.keys.len()
                {
                    return err(format!(
                        "the hints of input {i} are out of order or out of range"
                    ));
                }
                last = Some(h.key_index);
            }
            let mut last: Option<u8> = None;
            for a in &input.auths {
                if last.is_some_and(|l| a.key_index <= l) {
                    return err(format!("the signatures of input {i} are out of order"));
                }
                last = Some(a.key_index);
                let Some(key_id) = branch.keys.get(a.key_index as usize) else {
                    return err(format!(
                        "input {i} has a signature for a key the branch lacks"
                    ));
                };
                if !flag_ok(a.sighash_flag, i, n_out) {
                    return err(format!("input {i} has a signature with an invalid flag"));
                }
                let bundle = KeyBundle::from_bytes(a.key_bundle.as_ref()).map_err(|_| {
                    WalletError::Psqt(format!("input {i} has a malformed key bundle"))
                })?;
                if bundle.key_id() != *key_id {
                    return err(format!(
                        "input {i} has a key bundle that is not the key the policy names"
                    ));
                }
                if a.ml_sig.is_none() && a.slh_sig.is_none() {
                    return err(format!("input {i} has an empty signature entry"));
                }
            }
        }
        if let Some(size) = self.final_size()
            && size > MAX_TX_BYTES
        {
            return err("the signed transaction would exceed the size limit");
        }
        Ok(())
    }

    /// Size in bytes of the final transaction, known once every input has
    /// its policy.
    pub fn final_size(&self) -> Option<usize> {
        let mut size = self.tx.base_len();
        for input in &self.inputs {
            let branch = Self::branch_of(input).ok()??;
            size += witness_len(
                input.policy.len(),
                branch.k as usize,
                branch.hashlock.is_some(),
            );
        }
        Some(size)
    }

    // ---- Encoding ----

    /// The canonical binary encoding.
    pub fn to_bytes(&self) -> Vec<u8> {
        let base = self.tx.base_bytes();
        let mut w = Writer::with_capacity(base.len() + 256);
        w.raw(PSQT_MAGIC)
            .u8(PSQT_VERSION)
            .raw(&self.domain)
            .u32(base.len() as u32)
            .raw(&base);
        for input in &self.inputs {
            let spent = input.spent.to_bytes();
            w.u16(spent.len() as u16)
                .raw(&spent)
                .u64(input.spent_height)
                .u8(u8::from(input.reward))
                .u8(input.sighash)
                .u16(input.policy.len() as u16)
                .raw(&input.policy)
                .u8(input.branch);
            match &input.preimage {
                Some(p) => w.u8(1).raw(p),
                None => w.u8(0),
            };
            w.u8(input.hints.len() as u8);
            for h in &input.hints {
                w.u8(h.key_index);
                write_path(&mut w, &h.path);
            }
            w.u8(input.auths.len() as u8);
            for a in &input.auths {
                w.u8(a.key_index)
                    .u8(a.sighash_flag)
                    .raw(a.key_bundle.as_ref());
                match &a.ml_sig {
                    Some(s) => w.u8(1).raw(s.as_ref()),
                    None => w.u8(0),
                };
                match &a.slh_sig {
                    Some(s) => w.u8(1).raw(s.as_ref()),
                    None => w.u8(0),
                };
            }
        }
        for output in &self.outputs {
            match &output.hint {
                Some(p) => {
                    w.u8(1);
                    write_path(&mut w, p);
                }
                None => {
                    w.u8(0);
                }
            }
        }
        w.0
    }

    /// Strict decoding: rejects truncation, trailing bytes, lengths outside
    /// their bounds, unknown versions and flags, and anything
    /// [`Psqt::check`] rejects. Exactly one byte string decodes to a given
    /// PSQT.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_PSQT_BYTES {
            return err("too large");
        }
        let mut r = Reader::new(bytes);
        let flag = |r: &mut Reader| -> Result<bool> {
            match r.u8().map_err(decode_err)? {
                0 => Ok(false),
                1 => Ok(true),
                _ => err("malformed: a presence flag must be 0 or 1"),
            }
        };
        if r.take(PSQT_MAGIC.len()).map_err(decode_err)? != PSQT_MAGIC {
            return err("not a PSQT");
        }
        if r.u8().map_err(decode_err)? != PSQT_VERSION {
            return err("unsupported PSQT version");
        }
        let domain: Hash32 = r.array().map_err(decode_err)?;
        let base = r.slice(MAX_TX_BYTES).map_err(decode_err)?;
        // The base followed by one empty witness per input is a transaction
        // the consensus decoder can read.
        let n_in = base
            .get(2..4)
            .and_then(|b| <[u8; 2]>::try_from(b).ok())
            .map(u16::from_le_bytes)
            .ok_or_else(|| WalletError::Psqt("malformed: truncated transaction".into()))?
            as usize;
        let mut full = Vec::with_capacity(base.len() + MIN_WITNESS_LEN * n_in);
        full.extend_from_slice(base);
        full.resize(base.len() + MIN_WITNESS_LEN * n_in, 0);
        let mut tx = Transaction::from_bytes(&full).map_err(decode_err)?;
        tx.witnesses.clear();
        let mut inputs = Vec::with_capacity(tx.inputs.len());
        for _ in 0..tx.inputs.len() {
            let spent_len = r.u16().map_err(decode_err)? as usize;
            let spent =
                TxOut::from_bytes(r.take(spent_len).map_err(decode_err)?).map_err(decode_err)?;
            let spent_height = r.u64().map_err(decode_err)?;
            let reward = flag(&mut r)?;
            let sighash = r.u8().map_err(decode_err)?;
            let policy_len = r.u16().map_err(decode_err)? as usize;
            if policy_len > MAX_POLICY_BYTES {
                return err("malformed: policy too large");
            }
            let policy = r.take(policy_len).map_err(decode_err)?.to_vec();
            let branch = r.u8().map_err(decode_err)?;
            let preimage = if flag(&mut r)? {
                Some(r.array().map_err(decode_err)?)
            } else {
                None
            };
            let n_hints = r.u8().map_err(decode_err)? as usize;
            if n_hints > MAX_KEYS_PER_BRANCH {
                return err("malformed: too many hints");
            }
            let mut hints = Vec::with_capacity(n_hints);
            for _ in 0..n_hints {
                let key_index = r.u8().map_err(decode_err)?;
                let path =
                    read_path(&mut r).map_err(|m| WalletError::Psqt(format!("malformed: {m}")))?;
                hints.push(KeyHint { key_index, path });
            }
            let n_auths = r.u8().map_err(decode_err)? as usize;
            if n_auths > MAX_KEYS_PER_BRANCH {
                return err("malformed: too many signatures");
            }
            let mut auths = Vec::with_capacity(n_auths);
            for _ in 0..n_auths {
                let key_index = r.u8().map_err(decode_err)?;
                let sighash_flag = r.u8().map_err(decode_err)?;
                let key_bundle = r.boxed().map_err(decode_err)?;
                let ml_sig = if flag(&mut r)? {
                    Some(r.boxed().map_err(decode_err)?)
                } else {
                    None
                };
                let slh_sig = if flag(&mut r)? {
                    Some(r.boxed().map_err(decode_err)?)
                } else {
                    None
                };
                auths.push(PartialAuth {
                    key_index,
                    sighash_flag,
                    key_bundle,
                    ml_sig,
                    slh_sig,
                });
            }
            inputs.push(PsqtInput {
                spent,
                spent_height,
                reward,
                sighash,
                policy,
                branch,
                preimage,
                hints,
                auths,
            });
        }
        let mut outputs = Vec::with_capacity(tx.outputs.len());
        for _ in 0..tx.outputs.len() {
            let hint = if flag(&mut r)? {
                Some(read_path(&mut r).map_err(|m| WalletError::Psqt(format!("malformed: {m}")))?)
            } else {
                None
            };
            outputs.push(PsqtOutput { hint });
        }
        r.finish().map_err(decode_err)?;
        Self::create(domain, tx, inputs, outputs)
    }

    /// The Base64 text form.
    pub fn to_base64(&self) -> String {
        base64_encode(&self.to_bytes())
    }

    /// Decodes the Base64 text form (surrounding white space is ignored).
    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes =
            base64_decode(text.trim()).map_err(|m| WalletError::Psqt(format!("malformed: {m}")))?;
        Self::from_bytes(&bytes)
    }

    // ---- Signatures ----

    /// The 32-byte message `A` (consensus section 6.3) that the key with
    /// `key_index` in the branch of `input` signs under `flag`.
    pub fn auth_message(&self, input: usize, key_index: u8, flag: SighashFlag) -> Result<Hash32> {
        let Some(entry) = self.inputs.get(input) else {
            return err("no such input");
        };
        let Some(branch) = Self::branch_of(entry)? else {
            return err(format!("the policy of input {input} is not known"));
        };
        let Some(key_id) = branch.keys.get(key_index as usize) else {
            return err("no such key in the branch");
        };
        let spent = self.spent_outputs();
        let cache = SighashCache::new(self.domain, &self.tx, &spent)?;
        Ok(cache.auth_message(input, flag, entry.branch, key_id)?)
    }

    /// Whether `a` carries both signatures and they verify for `input`.
    pub(crate) fn verify_pair(&self, input: usize, a: &PartialAuth) -> Result<bool> {
        let (Some(ml), Some(slh)) = (&a.ml_sig, &a.slh_sig) else {
            return Ok(false);
        };
        let Some(flag) = SighashFlag::from_u8(a.sighash_flag) else {
            return Ok(false);
        };
        let Ok(bundle) = KeyBundle::from_bytes(a.key_bundle.as_ref()) else {
            return Ok(false);
        };
        let message = self.auth_message(input, a.key_index, flag)?;
        Ok(pqdual::verify_auth(&bundle, &message, &ml[..], &slh[..]))
    }

    /// The state of every participant that has given something for `input`.
    pub fn signer_states(&self, input: usize) -> Result<Vec<(u8, SignerState)>> {
        let Some(entry) = self.inputs.get(input) else {
            return err("no such input");
        };
        entry
            .auths
            .iter()
            .map(|a| {
                let state = match (&a.ml_sig, &a.slh_sig) {
                    (Some(_), Some(_)) => {
                        if self.verify_pair(input, a)? {
                            SignerState::Complete
                        } else {
                            SignerState::Invalid
                        }
                    }
                    (Some(_), None) => SignerState::MlDsaOnly,
                    _ => SignerState::SlhDsaOnly,
                };
                Ok((a.key_index, state))
            })
            .collect()
    }

    /// Adds a complete authorization of the key with `key_index` for
    /// `input`. The pair is verified first; an authorization that does not
    /// verify is refused. A key that already has a pair that verifies is
    /// refused unless the new signatures are the very same; an entry that
    /// does not verify (a lone component, or a pair somebody made up) is
    /// replaced.
    pub fn add_signature(
        &mut self,
        input: usize,
        key_index: u8,
        flag: SighashFlag,
        bundle: &KeyBundle,
        signatures: &AuthSignatures,
    ) -> Result<()> {
        let new = PartialAuth {
            key_index,
            sighash_flag: flag.to_u8(),
            key_bundle: Box::new(bundle.to_bytes()),
            ml_sig: Some(signatures.ml_sig.clone()),
            slh_sig: Some(signatures.slh_sig.clone()),
        };
        let Some(entry) = self.inputs.get(input) else {
            return err("no such input");
        };
        let Some(branch) = Self::branch_of(entry)? else {
            return err(format!("the policy of input {input} is not known"));
        };
        if branch.keys.get(key_index as usize) != Some(&bundle.key_id()) {
            return err("the key bundle is not the key the policy names");
        }
        if !flag_ok(flag.to_u8(), input, self.tx.outputs.len()) {
            return err("SINGLE without a matching output");
        }
        if !self.verify_pair(input, &new)? {
            return err(format!(
                "the signatures of key {key_index} for input {input} do not verify"
            ));
        }
        let Some(entry) = self.inputs.get(input) else {
            return err("no such input");
        };
        let at = entry
            .auths
            .iter()
            .position(|a| a.key_index >= key_index)
            .unwrap_or(entry.auths.len());
        let existing = entry
            .auths
            .get(at)
            .filter(|existing| existing.key_index == key_index)
            .cloned();
        // An entry that is there and is not this very pair stays only if it
        // verifies: whoever carried the PSQT cannot keep the holder of a
        // key from signing by filling its place with something else.
        if let Some(existing) = &existing
            && *existing != new
            && self.verify_pair(input, existing)?
        {
            return err(format!(
                "key {key_index} already has signatures for input {input}"
            ));
        }
        let Some(entry) = self.inputs.get_mut(input) else {
            return err("no such input");
        };
        match existing {
            Some(_) => {
                if let Some(slot) = entry.auths.get_mut(at) {
                    *slot = new;
                }
            }
            None => entry.auths.insert(at, new),
        }
        self.finalized = None;
        Ok(())
    }

    /// Sets the hash-lock preimage of `input` after checking that it opens
    /// the lock of the chosen branch.
    pub fn set_preimage(&mut self, input: usize, preimage: [u8; 32]) -> Result<()> {
        let Some(entry) = self.inputs.get_mut(input) else {
            return err("no such input");
        };
        match Self::branch_of(entry)?.and_then(|b| b.hashlock) {
            Some(lock) if sha256(&preimage) == lock => {
                entry.preimage = Some(preimage);
                self.finalized = None;
                Ok(())
            }
            Some(_) => err("the preimage does not open the hash lock"),
            None => err("the branch has no hash lock"),
        }
    }

    // ---- Combine ----

    /// Merges what `other` collected into this PSQT. Refused, with nothing
    /// changed, when the two are not about the same thing: another network,
    /// another transaction, another spent output, policy, branch or
    /// requested flag for an input, or two different signatures (or
    /// preimages or hints) for the same place.
    ///
    /// ML-DSA-87 signing is randomized, so the same key signing the same
    /// transaction twice gives two different valid signatures. Two copies
    /// that were signed independently by the same key therefore conflict;
    /// drop one of them.
    pub fn combine(&mut self, other: &Psqt) -> Result<()> {
        self.check()?;
        other.check()?;
        if self.domain != other.domain {
            return err("combine: the PSQTs are for different networks");
        }
        if self.tx != other.tx {
            return err("combine: the PSQTs carry different transactions");
        }
        let mut merged = self.clone();
        for (i, (mine, theirs)) in merged.inputs.iter_mut().zip(&other.inputs).enumerate() {
            if mine.spent != theirs.spent
                || mine.spent_height != theirs.spent_height
                || mine.reward != theirs.reward
            {
                return err(format!("combine: input {i} spends different outputs"));
            }
            if mine.sighash != theirs.sighash {
                return err(format!("combine: input {i} asks for different flags"));
            }
            if theirs.policy.is_empty() {
                continue;
            }
            if mine.policy.is_empty() {
                *mine = theirs.clone();
                continue;
            }
            if mine.policy != theirs.policy {
                return err(format!("combine: input {i} has different policies"));
            }
            if mine.branch != theirs.branch {
                return err(format!("combine: input {i} selects different branches"));
            }
            match (&mine.preimage, &theirs.preimage) {
                (Some(a), Some(b)) if a != b => {
                    return err(format!("combine: input {i} has conflicting preimages"));
                }
                (None, Some(b)) => mine.preimage = Some(*b),
                _ => {}
            }
            for h in &theirs.hints {
                match mine.hints.iter().find(|m| m.key_index == h.key_index) {
                    Some(m) if m.path != h.path => {
                        return err(format!("combine: input {i} has conflicting hints"));
                    }
                    Some(_) => {}
                    None => mine.hints.push(*h),
                }
            }
            mine.hints.sort_by_key(|h| h.key_index);
            for a in &theirs.auths {
                match mine.auths.iter_mut().find(|m| m.key_index == a.key_index) {
                    None => mine.auths.push(a.clone()),
                    Some(m) => {
                        let conflict = m.sighash_flag != a.sighash_flag
                            || m.key_bundle != a.key_bundle
                            || matches!((&m.ml_sig, &a.ml_sig), (Some(x), Some(y)) if x != y)
                            || matches!((&m.slh_sig, &a.slh_sig), (Some(x), Some(y)) if x != y);
                        if conflict {
                            return err(format!(
                                "combine: input {i} has conflicting signatures for key {}",
                                a.key_index
                            ));
                        }
                        if m.ml_sig.is_none() {
                            m.ml_sig = a.ml_sig.clone();
                        }
                        if m.slh_sig.is_none() {
                            m.slh_sig = a.slh_sig.clone();
                        }
                    }
                }
            }
            mine.auths.sort_by_key(|a| a.key_index);
        }
        for (i, (mine, theirs)) in merged.outputs.iter_mut().zip(&other.outputs).enumerate() {
            match (&mine.hint, &theirs.hint) {
                (Some(a), Some(b)) if a != b => {
                    return err(format!("combine: output {i} has conflicting hints"));
                }
                (None, Some(b)) => mine.hint = Some(*b),
                _ => {}
            }
        }
        merged.check()?;
        merged.finalized = None;
        *self = merged;
        Ok(())
    }

    // ---- Inspect ----

    /// The network whose `DOMAIN` this PSQT carries.
    pub fn network(&self) -> Option<Network> {
        Network::ALL
            .into_iter()
            .find(|n| n.params().domain() == self.domain)
    }

    /// A structured summary for display: where the money goes, how much,
    /// the fee, the lock conditions of the branches used and who has
    /// signed. Every complete pair of signatures is verified.
    pub fn inspect(&self) -> Result<PsqtSummary> {
        self.check()?;
        let network = self.network();
        let address = |c: &Hash32| network.map(|n| Address::new(n, *c).encode());
        let mut inputs = Vec::with_capacity(self.inputs.len());
        let mut complete = true;
        let mut total_in = 0u64;
        for (i, (entry, outpoint)) in self.inputs.iter().zip(&self.tx.inputs).enumerate() {
            let branch = Self::branch_of(entry)?;
            let signers = self.signer_states(i)?;
            let done = signers
                .iter()
                .filter(|(_, s)| *s == SignerState::Complete)
                .count();
            let required = branch.as_ref().map_or(0, |b| b.k);
            let input_complete = branch.as_ref().is_some_and(|b| {
                done >= b.k as usize && (b.hashlock.is_none() || entry.preimage.is_some())
            });
            complete &= input_complete;
            total_in = total_in
                .checked_add(entry.spent.value())
                .ok_or_else(|| WalletError::Psqt("input values overflow".into()))?;
            inputs.push(InputSummary {
                outpoint: *outpoint,
                value: entry.spent.value(),
                address: entry.spent.commitment().and_then(address),
                reward: entry.reward,
                spent_height: entry.spent_height,
                policy_known: branch.is_some(),
                branch: entry.branch,
                required,
                keys: branch.as_ref().map_or(0, |b| b.keys.len() as u8),
                signers,
                complete: input_complete,
                sighash: entry.sighash,
                after_height: branch.as_ref().and_then(|b| b.after_height),
                after_time: branch.as_ref().and_then(|b| b.after_time),
                older: branch.as_ref().and_then(|b| b.older),
                needs_preimage: branch.as_ref().is_some_and(|b| b.hashlock.is_some()),
                has_preimage: entry.preimage.is_some(),
            });
        }
        let outputs = self
            .tx
            .outputs
            .iter()
            .zip(&self.outputs)
            .enumerate()
            .map(|(index, (out, meta))| {
                let mut s = OutputSummary {
                    index,
                    kind: OutputKind::Pay,
                    value: out.value(),
                    address: out.commitment().and_then(address),
                    hint: meta.hint,
                    name: None,
                    name_op: None,
                    target: None,
                    data: None,
                };
                match out {
                    TxOut::Pay { .. } => {}
                    TxOut::Data { payload } => {
                        s.kind = OutputKind::Data;
                        s.data = Some(payload.clone());
                    }
                    TxOut::NameCommit { .. } => s.kind = OutputKind::NameCommit,
                    TxOut::Name {
                        op, name, target, ..
                    } => {
                        s.kind = OutputKind::Name;
                        s.name = Some(String::from_utf8_lossy(name).into_owned());
                        s.name_op = Some(op.code());
                        s.target = address(target);
                    }
                }
                s
            })
            .collect();
        let total_out = self
            .tx
            .output_value()
            .ok_or_else(|| WalletError::Psqt("output values overflow".into()))?;
        Ok(PsqtSummary {
            network,
            txid: self.txid(),
            inputs,
            outputs,
            total_in,
            total_out,
            fee: total_in.checked_sub(total_out),
            name_fee: name_fee(&self.tx),
            final_size: self.final_size(),
            complete,
        })
    }

    // ---- Finalize and extract ----

    /// Builds the witnesses and verifies everything.
    ///
    /// For every input the policy must be known, the preimage present if
    /// the branch has a hash lock, and `k` participants complete: both
    /// components present and verifying together. (With more than `k`
    /// complete participants the `k` with the lowest key indexes are used.)
    /// An entry that does not verify is left out; it stops the PSQT only
    /// if fewer than `k` valid ones remain.
    /// The assembled transaction then goes through the consensus checks of
    /// `qubiqoin-core` against `view` in the context `ctx`, signatures
    /// included. Only then can [`Psqt::extract`] return it.
    pub fn finalize(&mut self, ctx: &TxContext, view: &impl StateView) -> Result<TxEffects> {
        self.finalized = None;
        self.check()?;
        if ctx.domain != self.domain {
            return err("the PSQT is for another network");
        }
        let mut witnesses = Vec::with_capacity(self.inputs.len());
        for (i, entry) in self.inputs.iter().enumerate() {
            let Some(branch) = Self::branch_of(entry)? else {
                return err(format!("input {i}: the policy is not known"));
            };
            if branch.hashlock.is_some() && entry.preimage.is_none() {
                return err(format!("input {i}: the hash-lock preimage is missing"));
            }
            let k = branch.k as usize;
            let mut auths = Vec::with_capacity(k);
            let mut incomplete = 0usize;
            let mut invalid: Vec<u8> = Vec::new();
            for a in &entry.auths {
                if auths.len() == k {
                    break;
                }
                let (Some(ml), Some(slh)) = (&a.ml_sig, &a.slh_sig) else {
                    incomplete += 1;
                    continue;
                };
                if !self.verify_pair(i, a)? {
                    invalid.push(a.key_index);
                    continue;
                }
                auths.push(Auth {
                    key_index: a.key_index,
                    sighash_flag: a.sighash_flag,
                    key_bundle: a.key_bundle.clone(),
                    ml_sig: ml.clone(),
                    slh_sig: slh.clone(),
                });
            }
            if auths.len() != k {
                if let Some(key) = invalid.first() {
                    return err(format!(
                        "input {i}: the signatures of key {key} do not verify, and only {} of {k} required authorizations are complete",
                        auths.len()
                    ));
                }
                return err(format!(
                    "input {i}: {} of {k} required authorizations are complete{}",
                    auths.len(),
                    if incomplete > 0 {
                        " (a participant has given only one of the two signatures)"
                    } else {
                        ""
                    }
                ));
            }
            witnesses.push(Witness {
                policy: entry.policy.clone(),
                branch: entry.branch,
                preimage: entry.preimage,
                auths,
            });
        }
        let mut tx = self.tx.clone();
        tx.witnesses = witnesses;
        let pending = check_tx(ctx, view, &TxOverlay::new(), &tx)?;
        let effects = pending.verify_signatures(&tx)?;
        self.finalized = Some(tx);
        Ok(effects)
    }

    /// Whether `finalize` succeeded and nothing changed since.
    pub fn is_finalized(&self) -> bool {
        self.finalized.is_some()
    }

    /// The fully authorized, verified transaction. Fails unless
    /// [`Psqt::finalize`] succeeded: a PSQT never yields a transaction that
    /// lacks an authorization.
    pub fn extract(&self) -> Result<Transaction> {
        match &self.finalized {
            Some(tx) => Ok(tx.clone()),
            None => err("the PSQT is not finalized"),
        }
    }

    /// A view of the chain made of nothing but this PSQT's own claims about
    /// the outputs it spends, for a device without chain access. It cannot
    /// answer questions about name records, so transactions with a NAME
    /// output are finalized by an online wallet.
    pub fn self_view(&self) -> PsqtView<'_> {
        PsqtView { psqt: self }
    }
}

/// See [`Psqt::self_view`].
pub struct PsqtView<'a> {
    psqt: &'a Psqt,
}

impl RewardView for PsqtView<'_> {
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

impl StateView for PsqtView<'_> {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        Ok(self
            .psqt
            .tx
            .inputs
            .iter()
            .position(|o| o == outpoint)
            .and_then(|i| self.psqt.inputs.get(i))
            .map(|entry| Utxo {
                output: entry.spent.clone(),
                height: entry.spent_height,
                reward: entry.reward,
            }))
    }
    fn name(&self, _name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        Err(CoreError::Storage(
            "name records are not available without chain access".into(),
        ))
    }
    fn main_hash(&self, _height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Ok(None)
    }
    fn share_seen(&self, _hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Purpose;
    use qubiqoin_core::tx::TX_VERSION;

    /// A well-formed key bundle nobody holds the keys of.
    fn bundle(seed: u8) -> Box<[u8; KEY_BUNDLE_LEN]> {
        let mut b = Box::new([seed; KEY_BUNDLE_LEN]);
        b[0] = 1;
        b
    }

    fn key_id(seed: u8) -> Hash32 {
        KeyBundle::from_bytes(bundle(seed).as_ref())
            .unwrap()
            .key_id()
    }

    fn sample() -> Psqt {
        let policy = Policy::multisig(2, &[key_id(1), key_id(2), key_id(3)]).unwrap();
        let htlc = Policy::htlc(key_id(4), key_id(5), sha256(&[9; 32]), 700).unwrap();
        let tx = Transaction {
            version: TX_VERSION,
            inputs: vec![
                OutPoint {
                    txid: [0x11; 32],
                    index: 0,
                },
                OutPoint {
                    txid: [0x22; 32],
                    index: 3,
                },
            ],
            outputs: vec![
                TxOut::Pay {
                    value: 700,
                    commitment: [0x33; 32],
                },
                TxOut::Data {
                    payload: b"memo".to_vec(),
                },
                TxOut::Pay {
                    value: 250,
                    commitment: [0x44; 32],
                },
            ],
            witnesses: vec![],
        };
        let mut a = PsqtInput::new(
            TxOut::Pay {
                value: 600,
                commitment: policy.commitment(),
            },
            41,
            false,
            policy.encode(),
            0,
        );
        a.hints.push(KeyHint {
            key_index: 1,
            path: KeyPath::new(0, Purpose::Receive, 7),
        });
        let mut b = PsqtInput::new(
            TxOut::Pay {
                value: 400,
                commitment: htlc.policy.commitment(),
            },
            45,
            true,
            htlc.policy.encode(),
            htlc.claim_branch,
        );
        b.preimage = Some([9; 32]);
        let outputs = vec![
            PsqtOutput::default(),
            PsqtOutput::default(),
            PsqtOutput {
                hint: Some(KeyPath::new(0, Purpose::Change, 2)),
            },
        ];
        Psqt::create([0x77; 32], tx, vec![a, b], outputs).unwrap()
    }

    /// The sample with unverifiable signature bytes in place (enough for
    /// the encoding and combine tests, which do not verify signatures).
    fn with_fake_signatures() -> Psqt {
        let mut p = sample();
        let policy = Policy::decode(&p.inputs[0].policy).unwrap();
        let keys = &policy.branch(0).unwrap().keys;
        let seed_of = |id: &Hash32| (1u8..=3).find(|s| key_id(*s) == *id).unwrap();
        p.inputs[0].auths.push(PartialAuth {
            key_index: 0,
            sighash_flag: 0x01,
            key_bundle: bundle(seed_of(&keys[0])),
            ml_sig: Some(Box::new([0xa1; ML_SIG_LEN])),
            slh_sig: None,
        });
        p.inputs[0].auths.push(PartialAuth {
            key_index: 2,
            sighash_flag: 0x01,
            key_bundle: bundle(seed_of(&keys[2])),
            ml_sig: Some(Box::new([0xa2; ML_SIG_LEN])),
            slh_sig: Some(Box::new([0xb2; SLH_SIG_LEN])),
        });
        p.check().unwrap();
        p
    }

    #[test]
    fn encoding_round_trips_and_is_canonical() {
        for p in [sample(), with_fake_signatures()] {
            let bytes = p.to_bytes();
            assert!(bytes.starts_with(b"psqt\xff\x01"));
            let back = Psqt::from_bytes(&bytes).unwrap();
            assert_eq!(back, p);
            assert_eq!(back.to_bytes(), bytes);
            let text = p.to_base64();
            assert!(text.starts_with("cHNxdP8B"));
            assert_eq!(Psqt::from_base64(&format!("  {text}\n")).unwrap(), p);
            assert_eq!(back.txid(), p.tx.txid());
        }
    }

    #[test]
    fn decoding_is_strict() {
        let p = with_fake_signatures();
        let bytes = p.to_bytes();
        // Truncation at every length (sampled across the large signatures)
        // and trailing bytes.
        let mut cuts: Vec<usize> = (0..400).collect();
        cuts.extend((400..bytes.len()).step_by(997));
        cuts.push(bytes.len() - 1);
        for cut in cuts {
            assert!(Psqt::from_bytes(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(Psqt::from_bytes(&long).is_err());
        // Magic, version.
        let mut b = bytes.clone();
        b[0] = b'P';
        assert_eq!(
            Psqt::from_bytes(&b).unwrap_err(),
            WalletError::Psqt("not a PSQT".into())
        );
        let mut b = bytes.clone();
        b[5] = 2;
        assert_eq!(
            Psqt::from_bytes(&b).unwrap_err(),
            WalletError::Psqt("unsupported PSQT version".into())
        );
        // Too large before anything is parsed.
        assert_eq!(
            Psqt::from_bytes(&vec![0u8; MAX_PSQT_BYTES + 1]).unwrap_err(),
            WalletError::Psqt("too large".into())
        );
        assert!(Psqt::from_base64("not base64!").is_err());
        assert!(Psqt::from_base64("").is_err());
        // Every single-byte change in the head of the encoding (domain,
        // transaction, first input's metadata and policy) either fails to
        // decode or decodes to a different PSQT: nothing is ignored.
        for at in 0..300 {
            let mut b = bytes.clone();
            b[at] ^= 0x01;
            match Psqt::from_bytes(&b) {
                Err(_) => {}
                Ok(other) => {
                    assert_ne!(other, p, "byte {at} is ignored");
                    assert_eq!(other.to_bytes(), b, "byte {at}: not canonical");
                }
            }
        }
    }

    #[test]
    fn check_rejects_inconsistent_content() {
        let good = sample();
        let broken = |f: &dyn Fn(&mut Psqt)| {
            let mut p = good.clone();
            f(&mut p);
            p.check().is_err() && Psqt::from_bytes(&p.to_bytes()).is_err()
        };
        // The policy is not the one the spent output commits to.
        assert!(broken(&|p| {
            p.inputs[0].spent = TxOut::Pay {
                value: 600,
                commitment: [1; 32],
            }
        }));
        // A branch the policy lacks; an undefined flag; SINGLE without a
        // matching output is impossible here (three outputs, two inputs),
        // so use an undefined value.
        assert!(broken(&|p| p.inputs[0].branch = 1));
        assert!(broken(&|p| p.inputs[0].sighash = 0x04));
        assert!(broken(&|p| p.inputs[1].sighash = 0x00));
        // A preimage that does not open the lock, or on a branch without one.
        assert!(broken(&|p| p.inputs[1].preimage = Some([8; 32])));
        assert!(broken(&|p| p.inputs[0].preimage = Some([9; 32])));
        // An unspendable spent output.
        assert!(broken(&|p| {
            p.inputs[0].spent = TxOut::Data { payload: vec![] }
        }));
        // Hints out of range or out of order.
        assert!(broken(&|p| p.inputs[0].hints[0].key_index = 3));
        assert!(broken(&|p| {
            let h = p.inputs[0].hints[0];
            p.inputs[0].hints.push(h)
        }));
        // A key bundle that is not the key the policy names.
        assert!(broken(&|p| {
            p.inputs[0].auths.push(PartialAuth {
                key_index: 0,
                sighash_flag: 1,
                key_bundle: bundle(9),
                ml_sig: Some(Box::new([0; ML_SIG_LEN])),
                slh_sig: None,
            })
        }));
        // An entry without any signature.
        let mut p = with_fake_signatures();
        p.inputs[0].auths[0].ml_sig = None;
        assert!(p.check().is_err());
        // Witnesses in the transaction, missing entries.
        let mut p = good.clone();
        p.outputs.pop();
        assert!(p.check().is_err());
        let mut p = good.clone();
        p.inputs.pop();
        assert!(p.check().is_err());
        // An input without a policy must carry nothing else.
        let mut p = good.clone();
        p.inputs[0].policy.clear();
        assert!(p.check().is_err());
        p.inputs[0].hints.clear();
        p.check().unwrap();
        assert_eq!(p.final_size(), None);
        assert_eq!(Psqt::from_bytes(&p.to_bytes()).unwrap(), p);
    }

    #[test]
    fn sizes_follow_from_the_policies() {
        let p = sample();
        let multisig_policy = p.inputs[0].policy.len();
        let htlc_policy = p.inputs[1].policy.len();
        assert_eq!(multisig_policy, 2 + 3 + 3 * 32);
        let want = p.tx.base_len()
            + (2 + multisig_policy + 1 + 1 + 1 + 2 * AUTH_LEN)
            + (2 + htlc_policy + 1 + 1 + 32 + 1 + AUTH_LEN);
        assert_eq!(p.final_size(), Some(want));
        // A single-owner input is 36 + 37,120 bytes.
        assert_eq!(witness_len(37, 1, false), 37_120);
    }

    #[test]
    fn inspect_shows_destinations_amounts_fee_and_locks() {
        let p = with_fake_signatures();
        let s = p.inspect().unwrap();
        assert_eq!(s.network, None, "an unknown DOMAIN names no network");
        assert_eq!(s.txid, p.txid());
        assert_eq!((s.total_in, s.total_out, s.fee), (1000, 950, Some(50)));
        assert_eq!(s.name_fee, 0);
        assert!(!s.complete);
        assert_eq!(s.inputs.len(), 2);
        assert_eq!(s.inputs[0].value, 600);
        assert_eq!((s.inputs[0].required, s.inputs[0].keys), (2, 3));
        // One component only, and a pair of bytes that does not verify.
        assert_eq!(
            s.inputs[0].signers,
            vec![(0, SignerState::MlDsaOnly), (2, SignerState::Invalid)]
        );
        assert!(!s.inputs[0].complete);
        assert!(s.inputs[1].needs_preimage && s.inputs[1].has_preimage);
        assert!(s.inputs[1].reward);
        assert_eq!(s.inputs[1].spent_height, 45);
        assert_eq!(s.inputs[1].after_height, None);
        assert_eq!(s.outputs.len(), 3);
        assert_eq!(s.outputs[0].kind, OutputKind::Pay);
        assert_eq!(s.outputs[0].value, 700);
        assert_eq!(s.outputs[1].kind, OutputKind::Data);
        assert_eq!(s.outputs[1].data.as_deref(), Some(&b"memo"[..]));
        assert_eq!(s.outputs[2].hint, Some(KeyPath::new(0, Purpose::Change, 2)));
        // The refund branch shows its height lock.
        let mut refund = sample();
        let htlc = Policy::htlc(key_id(4), key_id(5), sha256(&[9; 32]), 700).unwrap();
        refund.inputs[1].branch = htlc.refund_branch;
        refund.inputs[1].preimage = None;
        let s = refund.inspect().unwrap();
        assert_eq!(s.inputs[1].after_height, Some(700));
        assert!(!s.inputs[1].needs_preimage);
        // With the DOMAIN of a real network the addresses are shown in full.
        let mut real = sample();
        real.domain = Network::Devnet.params().domain();
        let s = real.inspect().unwrap();
        assert_eq!(s.network, Some(Network::Devnet));
        assert_eq!(
            s.outputs[0].address.as_deref(),
            Some(Address::new(Network::Devnet, [0x33; 32]).encode().as_str())
        );
        // Outputs above inputs: a transaction still to be funded.
        let mut unfunded = sample();
        unfunded.tx.outputs[0] = TxOut::Pay {
            value: 5_000,
            commitment: [0x33; 32],
        };
        assert_eq!(unfunded.inspect().unwrap().fee, None);
    }

    #[test]
    fn combine_merges_and_refuses_mismatches() {
        let base = sample();
        let full = with_fake_signatures();
        // One copy holds key 0's ML-DSA component, the other key 2's pair
        // and key 0's SLH-DSA component.
        let mut left = base.clone();
        left.inputs[0].auths.push(full.inputs[0].auths[0].clone());
        let mut right = base.clone();
        right.inputs[0].auths.push(PartialAuth {
            ml_sig: None,
            slh_sig: Some(Box::new([0xb1; SLH_SIG_LEN])),
            ..full.inputs[0].auths[0].clone()
        });
        right.inputs[0].auths.push(full.inputs[0].auths[1].clone());
        right.inputs[1].preimage = None;
        right.outputs[2].hint = None;
        let mut merged = left.clone();
        merged.combine(&right).unwrap();
        assert_eq!(merged.inputs[0].auths.len(), 2);
        assert!(merged.inputs[0].auths[0].has_both());
        assert!(merged.inputs[0].auths[1].has_both());
        assert_eq!(merged.inputs[1].preimage, Some([9; 32]));
        // The other way round gives the same PSQT, and combining is
        // idempotent.
        let mut other_way = right.clone();
        other_way.combine(&left).unwrap();
        assert_eq!(other_way, merged);
        let again = merged.clone();
        merged.combine(&right).unwrap();
        merged.combine(&left).unwrap();
        assert_eq!(merged, again);

        let refuse = |mine: &Psqt, theirs: &Psqt, what: &str| {
            let mut m = mine.clone();
            let e = m.combine(theirs).unwrap_err();
            assert!(format!("{e}").contains(what), "{e}");
            assert_eq!(&m, mine, "a refused combine changed the PSQT");
        };
        // Another network.
        let mut t = base.clone();
        t.domain = [0x78; 32];
        refuse(&base, &t, "different networks");
        // Another transaction (an output value changed).
        let mut t = base.clone();
        t.tx.outputs[0] = TxOut::Pay {
            value: 701,
            commitment: [0x33; 32],
        };
        refuse(&base, &t, "different transactions");
        // Another spent output value.
        let mut t = base.clone();
        t.inputs[1].spent_height = 46;
        refuse(&base, &t, "different outputs");
        // Another branch of the same policy.
        let mut t = base.clone();
        let htlc = Policy::htlc(key_id(4), key_id(5), sha256(&[9; 32]), 700).unwrap();
        t.inputs[1].branch = htlc.refund_branch;
        t.inputs[1].preimage = None;
        refuse(&base, &t, "different branches");
        // Another policy for the same commitment cannot be built without a
        // hash collision; another requested flag can.
        let mut t = base.clone();
        t.inputs[0].sighash = 0x81;
        refuse(&base, &t, "different flags");
        // Conflicting signatures: the same key, different bytes.
        let mut t = left.clone();
        t.inputs[0].auths[0].ml_sig = Some(Box::new([0xcc; ML_SIG_LEN]));
        refuse(&left, &t, "conflicting signatures");
        let mut t = full.clone();
        t.inputs[0].auths[1].slh_sig = Some(Box::new([0xcc; SLH_SIG_LEN]));
        refuse(&full, &t, "conflicting signatures");
        let mut t = left.clone();
        t.inputs[0].auths[0].sighash_flag = 0x81;
        refuse(&left, &t, "conflicting signatures");
        // Conflicting hints.
        let mut t = base.clone();
        t.outputs[2].hint = Some(KeyPath::new(0, Purpose::Change, 3));
        refuse(&base, &t, "conflicting hints");
        let mut t = base.clone();
        t.inputs[0].hints[0].path = KeyPath::new(0, Purpose::Receive, 8);
        refuse(&base, &t, "conflicting hints");
    }

    #[test]
    fn combine_fills_in_an_unknown_policy() {
        let full = sample();
        let mut blank = full.clone();
        blank.inputs[0].policy.clear();
        blank.inputs[0].hints.clear();
        blank.check().unwrap();
        let mut m = blank.clone();
        m.combine(&full).unwrap();
        assert_eq!(m, full);
        let mut m = full.clone();
        m.combine(&blank).unwrap();
        assert_eq!(m, full);
    }

    #[test]
    fn nothing_is_extracted_before_finalize_and_fakes_do_not_finalize() {
        let params = Network::Devnet.params();
        let mut p = with_fake_signatures();
        p.domain = params.domain();
        assert!(!p.is_finalized());
        assert_eq!(
            p.extract().unwrap_err(),
            WalletError::Psqt("the PSQT is not finalized".into())
        );
        let ctx = TxContext::new(&params, 100, 0);
        // Input 0 has one single component and one pair that does not verify.
        let view = p.clone();
        let e = p.finalize(&ctx, &view.self_view()).unwrap_err();
        assert!(format!("{e}").contains("do not verify"), "{e}");
        assert!(p.extract().is_err());
        // Without the bad pair: one of two, and the message says why.
        p.inputs[0].auths.pop();
        let view = p.clone();
        let e = p.finalize(&ctx, &view.self_view()).unwrap_err();
        assert!(format!("{e}").contains("0 of 2 required"), "{e}");
        assert!(
            format!("{e}").contains("only one of the two signatures"),
            "{e}"
        );
        assert!(p.extract().is_err());
        // Another network's context.
        let testnet = Network::Testnet.params();
        let ctx = TxContext::new(&testnet, 100, 0);
        let view = p.clone();
        assert!(p.finalize(&ctx, &view.self_view()).is_err());
        // add_signature refuses signatures that do not verify.
        let fake = AuthSignatures {
            ml_sig: Box::new([1; ML_SIG_LEN]),
            slh_sig: Box::new([2; SLH_SIG_LEN]),
        };
        let policy = Policy::decode(&p.inputs[0].policy).unwrap();
        let id1 = policy.branch(0).unwrap().keys[1];
        let seed = (1u8..=3).find(|s| key_id(*s) == id1).unwrap();
        let b = KeyBundle::from_bytes(bundle(seed).as_ref()).unwrap();
        let before = p.clone();
        assert!(p.add_signature(0, 1, SighashFlag::All, &b, &fake).is_err());
        assert!(p.add_signature(0, 0, SighashFlag::All, &b, &fake).is_err());
        assert!(p.add_signature(9, 1, SighashFlag::All, &b, &fake).is_err());
        assert_eq!(p, before);
        // The preimage setter checks the lock.
        assert!(p.set_preimage(1, [8; 32]).is_err());
        assert!(p.set_preimage(0, [9; 32]).is_err());
        p.set_preimage(1, [9; 32]).unwrap();
    }
}
