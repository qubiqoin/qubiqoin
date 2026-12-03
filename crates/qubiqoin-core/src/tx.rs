//! Transactions (specification section 5).
//!
//! ```text
//! Tx      = Base || Witness[n_in]
//! Base    = version u16 (= 1) || n_in u16 || TxIn[n_in] || n_out u16 || TxOut[n_out]
//! TxIn    = prev_txid Hash32 || prev_index u32
//! TxOut   = kind u8 || body
//! Witness = policy_len u16 || policy[policy_len] || branch u8
//!           || has_preimage u8 (0 or 1) || preimage [32] (only when has_preimage = 1)
//!           || n_auth u8 || Auth[n_auth]
//! Auth    = key_index u8 || sighash_flag u8 || KeyBundle [2657] || ml_sig [4627] || slh_sig [29792]
//! ```
//!
//! [`Transaction::from_bytes`] is strict: it accepts exactly one encoding of
//! every transaction and rejects everything that can be decided from the
//! transaction's own bytes without interpreting a policy: the bounds of
//! section 5, undefined sighash flags, SINGLE without a matching output
//! (section 6.1), key profiles other than `0x01` (section 3.1) and malformed
//! names (section 9.1). [`Transaction::check_bounds`] applies the same rules
//! to a transaction built in memory.
//!
//! What needs the witness's policy, the spent outputs or the chain (sections
//! 5.1, 5.2 and 9) is in [`crate::consensus::check_tx`]. In particular the
//! policy inside a witness is opaque bytes to the decoder: whether it is a
//! canonical policy, whether the branch exists, whether there are exactly `k`
//! authorizations and whether the key bundles are the ones the policy names
//! is decided by validation.

use crate::codec::{Reader, Writer};
use crate::emission::MAX_SUPPLY;
use crate::names::is_valid_name;
use crate::params::{MAX_DATA_BYTES, MAX_POLICY_BYTES, MAX_TX_BYTES, NAME_MAX_LEN, NAME_MIN_LEN};
use crate::sighash::{SighashBase, SighashFlag};
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged;
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, ML_SIG_LEN, PROFILE_V1, SLH_SIG_LEN};

pub const TX_VERSION: u16 = 1;

pub const KIND_PAY: u8 = 0;
pub const KIND_DATA: u8 = 1;
pub const KIND_NAME_COMMIT: u8 = 2;
pub const KIND_NAME: u8 = 3;

pub const NAME_OP_REGISTER: u8 = 0;
pub const NAME_OP_UPDATE: u8 = 1;
pub const NAME_OP_RENEW: u8 = 2;

/// Encoded length of an outpoint (and of a `TxIn`).
pub const OUTPOINT_LEN: usize = 36;
/// Encoded length of one participant authorization: 37,078 bytes.
pub const AUTH_LEN: usize = 2 + KEY_BUNDLE_LEN + ML_SIG_LEN + SLH_SIG_LEN;
/// The smallest witness the decoder can read: an empty policy field, no
/// preimage, no authorization. (A witness that passes validation holds a
/// policy of at least 37 bytes and at least one authorization of 37,078
/// bytes.)
pub const MIN_WITNESS_LEN: usize = 2 + 1 + 1 + 1;
/// The smallest transaction the decoder can read: one input, one empty DATA
/// output.
pub const MIN_TX_LEN: usize = 2 + 2 + OUTPOINT_LEN + 2 + 2 + MIN_WITNESS_LEN;

/// A reference to a transaction output: `txid || index`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OutPoint {
    pub txid: Hash32,
    pub index: u32,
}

impl OutPoint {
    pub fn encode(&self, w: &mut Writer) {
        w.raw(&self.txid).u32(self.index);
    }
    pub fn decode(r: &mut Reader) -> Result<Self> {
        Ok(Self {
            txid: r.array()?,
            index: r.u32()?,
        })
    }
    pub fn to_bytes(&self) -> [u8; OUTPOINT_LEN] {
        let mut b = [0u8; OUTPOINT_LEN];
        b[..32].copy_from_slice(&self.txid);
        b[32..].copy_from_slice(&self.index.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let o = Self::decode(&mut r)?;
        r.finish()?;
        Ok(o)
    }
}

/// `TxIn = prev_txid Hash32 || prev_index u32`: an input is the outpoint it
/// spends. There is no sequence number.
pub type TxIn = OutPoint;

/// The operation of a NAME output (specification section 9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameOp {
    /// `op = 0`: first registration; reveals the salt of the pre-commitment.
    Register { salt: [u8; 32] },
    /// `op = 1`: change target and/or owner; expiry unchanged.
    Update,
    /// `op = 2`: extend the expiry; owner and target may change too.
    Renew,
}

impl NameOp {
    pub fn code(&self) -> u8 {
        match self {
            Self::Register { .. } => NAME_OP_REGISTER,
            Self::Update => NAME_OP_UPDATE,
            Self::Renew => NAME_OP_RENEW,
        }
    }
}

/// A transaction output. Kinds 4-255 are reserved for upgrades and cannot be
/// represented, so they cannot be accepted by default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TxOut {
    /// Kind 0: `value` qubit controlled by the policy with this commitment.
    Pay { value: u64, commitment: Hash32 },
    /// Kind 1: up to 80 bytes of data. Carries no value, never enters the
    /// unspent output set and can never be spent.
    Data { payload: Vec<u8> },
    /// Kind 2: an ordinary spendable output that also publishes the
    /// pre-commitment of a name registration.
    NameCommit {
        value: u64,
        commitment: Hash32,
        commit_hash: Hash32,
    },
    /// Kind 3: a Q-ID name record owned by `commitment`.
    Name {
        value: u64,
        commitment: Hash32,
        op: NameOp,
        name: Vec<u8>,
        target: Hash32,
    },
}

impl TxOut {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Pay { .. } => KIND_PAY,
            Self::Data { .. } => KIND_DATA,
            Self::NameCommit { .. } => KIND_NAME_COMMIT,
            Self::Name { .. } => KIND_NAME,
        }
    }
    /// Value in qubit (0 for DATA).
    pub fn value(&self) -> u64 {
        match self {
            Self::Pay { value, .. } | Self::NameCommit { value, .. } | Self::Name { value, .. } => {
                *value
            }
            Self::Data { .. } => 0,
        }
    }
    /// The policy commitment that controls the output (none for DATA).
    pub fn commitment(&self) -> Option<&Hash32> {
        match self {
            Self::Pay { commitment, .. }
            | Self::NameCommit { commitment, .. }
            | Self::Name { commitment, .. } => Some(commitment),
            Self::Data { .. } => None,
        }
    }
    /// Whether the output enters the unspent output set (all kinds but DATA).
    pub fn is_spendable(&self) -> bool {
        !matches!(self, Self::Data { .. })
    }
    pub fn encoded_len(&self) -> usize {
        match self {
            Self::Pay { .. } => 1 + 8 + 32,
            Self::Data { payload } => 1 + 1 + payload.len(),
            Self::NameCommit { .. } => 1 + 8 + 32 + 32,
            Self::Name { op, name, .. } => {
                1 + 8
                    + 32
                    + 1
                    + 1
                    + name.len()
                    + 32
                    + if matches!(op, NameOp::Register { .. }) {
                        32
                    } else {
                        0
                    }
            }
        }
    }
    pub fn encode(&self, w: &mut Writer) {
        w.u8(self.kind());
        match self {
            Self::Pay { value, commitment } => {
                w.u64(*value).raw(commitment);
            }
            Self::Data { payload } => {
                w.u8(payload.len() as u8).raw(payload);
            }
            Self::NameCommit {
                value,
                commitment,
                commit_hash,
            } => {
                w.u64(*value).raw(commitment).raw(commit_hash);
            }
            Self::Name {
                value,
                commitment,
                op,
                name,
                target,
            } => {
                w.u64(*value)
                    .raw(commitment)
                    .u8(op.code())
                    .u8(name.len() as u8)
                    .raw(name)
                    .raw(target);
                if let NameOp::Register { salt } = op {
                    w.raw(salt);
                }
            }
        }
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.encoded_len());
        self.encode(&mut w);
        w.0
    }
    pub fn decode(r: &mut Reader) -> Result<Self> {
        let out = match r.u8()? {
            KIND_PAY => Self::Pay {
                value: r.u64()?,
                commitment: r.array()?,
            },
            KIND_DATA => {
                let len = r.u8()? as usize;
                if len > MAX_DATA_BYTES {
                    return Err(CoreError::Decode("DATA payload too long"));
                }
                Self::Data {
                    payload: r.take(len)?.to_vec(),
                }
            }
            KIND_NAME_COMMIT => Self::NameCommit {
                value: r.u64()?,
                commitment: r.array()?,
                commit_hash: r.array()?,
            },
            KIND_NAME => {
                let value = r.u64()?;
                let commitment = r.array()?;
                let op = r.u8()?;
                if op > NAME_OP_RENEW {
                    return Err(CoreError::Decode("unknown name operation"));
                }
                let len = r.u8()? as usize;
                if !(NAME_MIN_LEN..=NAME_MAX_LEN).contains(&len) {
                    return Err(CoreError::Decode("name length out of range"));
                }
                let name = r.take(len)?.to_vec();
                if !is_valid_name(&name) {
                    return Err(CoreError::Decode("malformed name"));
                }
                let target = r.array()?;
                let op = match op {
                    NAME_OP_REGISTER => NameOp::Register { salt: r.array()? },
                    NAME_OP_UPDATE => NameOp::Update,
                    _ => NameOp::Renew,
                };
                Self::Name {
                    value,
                    commitment,
                    op,
                    name,
                    target,
                }
            }
            _ => return Err(CoreError::Decode("unknown output kind")),
        };
        if out.value() > MAX_SUPPLY {
            return Err(CoreError::Decode("output value above the maximum supply"));
        }
        Ok(out)
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let o = Self::decode(&mut r)?;
        r.finish()?;
        Ok(o)
    }
    /// The first bound of section 5 this output breaks, if any (for outputs
    /// built in memory; the decoder enforces the same).
    fn bound_broken(&self) -> Option<&'static str> {
        match self {
            Self::Data { payload } if payload.len() > MAX_DATA_BYTES => {
                Some("DATA payload too long")
            }
            Self::Name { name, .. } if !(NAME_MIN_LEN..=NAME_MAX_LEN).contains(&name.len()) => {
                Some("name length out of range")
            }
            Self::Name { name, .. } if !is_valid_name(name) => Some("malformed name"),
            _ if self.value() > MAX_SUPPLY => Some("output value above the maximum supply"),
            _ => None,
        }
    }
}

/// One participant authorization (specification sections 3.2 and 5).
#[derive(Clone, PartialEq, Eq)]
pub struct Auth {
    /// Index of the participant's key in the selected branch.
    pub key_index: u8,
    /// Signature hash flag byte (section 6.1). Only the six defined values
    /// decode and validate.
    pub sighash_flag: u8,
    /// `profile || ml_pk || slh_pk` as bytes. Only profile `0x01` decodes
    /// and validates.
    pub key_bundle: Box<[u8; KEY_BUNDLE_LEN]>,
    /// ML-DSA-87 signature.
    pub ml_sig: Box<[u8; ML_SIG_LEN]>,
    /// SLH-DSA-SHAKE-256s signature.
    pub slh_sig: Box<[u8; SLH_SIG_LEN]>,
}

impl core::fmt::Debug for Auth {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Auth {{ key_index: {}, sighash_flag: {:#04x}, key_id: {}, ml_sig: {}.., slh_sig: {}.. }}",
            self.key_index,
            self.sighash_flag,
            hex::encode(self.key_id()),
            hex::encode(&self.ml_sig[..8]),
            hex::encode(&self.slh_sig[..8]),
        )
    }
}

impl Auth {
    /// `H("Qubiqoin/keybundle/v1", KeyBundle)` of the carried bundle bytes.
    pub fn key_id(&self) -> Hash32 {
        tagged(domains::KEY_BUNDLE, self.key_bundle.as_ref())
    }
    pub fn encode(&self, w: &mut Writer) {
        w.u8(self.key_index)
            .u8(self.sighash_flag)
            .raw(self.key_bundle.as_ref())
            .raw(self.ml_sig.as_ref())
            .raw(self.slh_sig.as_ref());
    }
    pub fn decode(r: &mut Reader) -> Result<Self> {
        let a = Self {
            key_index: r.u8()?,
            sighash_flag: r.u8()?,
            key_bundle: r.boxed()?,
            ml_sig: r.boxed()?,
            slh_sig: r.boxed()?,
        };
        match a.rule_broken() {
            Some(m) => Err(CoreError::Decode(m)),
            None => Ok(a),
        }
    }
    /// The defined flag, if the flag byte is one of the six defined values.
    pub fn flag(&self) -> Option<SighashFlag> {
        SighashFlag::from_u8(self.sighash_flag)
    }
    /// The profile byte of the carried key bundle.
    pub fn profile(&self) -> u8 {
        self.key_bundle.first().copied().unwrap_or(0)
    }
    /// The first context-free rule this authorization breaks, if any.
    fn rule_broken(&self) -> Option<&'static str> {
        if self.flag().is_none() {
            return Some("undefined sighash flag");
        }
        if self.profile() != PROFILE_V1 {
            return Some("unknown key profile");
        }
        None
    }
}

/// What authorizes the spend of one input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    /// The policy of the spent output, as bytes. It must hash to the output's
    /// commitment and decode canonically (section 5.1).
    pub policy: Vec<u8>,
    /// The branch of the policy this spend satisfies.
    pub branch: u8,
    /// Hash-lock preimage, present exactly when the branch has a hash lock.
    pub preimage: Option<[u8; 32]>,
    /// Exactly `k` participant authorizations, ascending by `key_index`.
    pub auths: Vec<Auth>,
}

impl Witness {
    pub fn encoded_len(&self) -> usize {
        2 + self.policy.len()
            + 1
            + 1
            + if self.preimage.is_some() { 32 } else { 0 }
            + 1
            + AUTH_LEN * self.auths.len()
    }
    pub fn encode(&self, w: &mut Writer) {
        w.u16(self.policy.len() as u16)
            .raw(&self.policy)
            .u8(self.branch);
        match &self.preimage {
            Some(p) => w.u8(1).raw(p),
            None => w.u8(0),
        };
        w.u8(self.auths.len() as u8);
        for a in &self.auths {
            a.encode(w);
        }
    }
    pub fn decode(r: &mut Reader) -> Result<Self> {
        let policy_len = r.u16()? as usize;
        if policy_len > MAX_POLICY_BYTES {
            return Err(CoreError::Decode("policy too large"));
        }
        let policy = r.take(policy_len)?.to_vec();
        let branch = r.u8()?;
        let preimage = match r.u8()? {
            0 => None,
            1 => Some(r.array()?),
            _ => return Err(CoreError::Decode("has_preimage must be 0 or 1")),
        };
        // The format states no bound for n_auth; validation requires exactly
        // k (1 to 16) of them.
        let n_auth = r.u8()? as usize;
        // Refuse a count the input cannot hold before allocating for it.
        if r.remaining() / AUTH_LEN < n_auth {
            return Err(CoreError::Decode("unexpected end of input"));
        }
        let mut auths = Vec::with_capacity(n_auth);
        for _ in 0..n_auth {
            auths.push(Auth::decode(r)?);
        }
        Ok(Self {
            policy,
            branch,
            preimage,
            auths,
        })
    }
    /// The first context-free rule this witness breaks as the witness of
    /// input `index` of a transaction with `n_out` outputs, if any.
    fn bound_broken(&self, index: usize, n_out: usize) -> Option<&'static str> {
        if self.policy.len() > MAX_POLICY_BYTES {
            return Some("policy too large");
        }
        if self.auths.len() > u8::MAX as usize {
            return Some("too many authorizations");
        }
        for a in &self.auths {
            if let Some(m) = a.rule_broken() {
                return Some(m);
            }
            // Section 6.1: with SINGLE, an input index i >= n_out is invalid.
            if a.flag().is_some_and(|f| f.base() == SighashBase::Single) && index >= n_out {
                return Some("SINGLE without a matching output");
            }
        }
        None
    }
}

/// The identifiers and size of a transaction, computed with one encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxIds {
    /// `H("Qubiqoin/txid/v1", Base)`.
    pub txid: Hash32,
    /// `H("Qubiqoin/wtxid/v1", Tx)`.
    pub wtxid: Hash32,
    /// Serialized size in bytes.
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    pub version: u16,
    pub inputs: Vec<TxIn>,
    pub outputs: Vec<TxOut>,
    /// One witness per input, in input order.
    pub witnesses: Vec<Witness>,
}

impl Transaction {
    /// `version || n_in || TxIn[n_in] || n_out || TxOut[n_out]`.
    pub fn encode_base(&self, w: &mut Writer) {
        w.u16(self.version).u16(self.inputs.len() as u16);
        for i in &self.inputs {
            i.encode(w);
        }
        w.u16(self.outputs.len() as u16);
        for o in &self.outputs {
            o.encode(w);
        }
    }
    pub fn base_len(&self) -> usize {
        2 + 2
            + OUTPOINT_LEN * self.inputs.len()
            + 2
            + self.outputs.iter().map(TxOut::encoded_len).sum::<usize>()
    }
    /// Serialized size in bytes, without serializing.
    pub fn encoded_len(&self) -> usize {
        self.base_len()
            + self
                .witnesses
                .iter()
                .map(Witness::encoded_len)
                .sum::<usize>()
    }
    pub fn base_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.base_len());
        self.encode_base(&mut w);
        w.0
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.encoded_len());
        self.encode_base(&mut w);
        for wit in &self.witnesses {
            wit.encode(&mut w);
        }
        w.0
    }
    pub fn size(&self) -> usize {
        self.encoded_len()
    }
    /// `H("Qubiqoin/txid/v1", Base)`: does not cover the witnesses.
    pub fn txid(&self) -> Hash32 {
        tagged(domains::TXID, &self.base_bytes())
    }
    /// `H("Qubiqoin/wtxid/v1", Tx)`: covers everything.
    pub fn wtxid(&self) -> Hash32 {
        tagged(domains::WTXID, &self.to_bytes())
    }
    /// Both identifiers and the size from a single serialization.
    pub fn ids(&self) -> TxIds {
        let bytes = self.to_bytes();
        let base = bytes.get(..self.base_len()).unwrap_or(&bytes);
        TxIds {
            txid: tagged(domains::TXID, base),
            wtxid: tagged(domains::WTXID, &bytes),
            size: bytes.len(),
        }
    }
    /// Sum of the output values, or `None` if it overflows.
    pub fn output_value(&self) -> Option<u64> {
        self.outputs
            .iter()
            .try_fold(0u64, |acc, o| acc.checked_add(o.value()))
    }

    /// The first bound of section 5 this transaction breaks, if any.
    fn bound_broken(&self) -> Option<&'static str> {
        if self.version != TX_VERSION {
            return Some("unsupported transaction version");
        }
        if self.inputs.is_empty() || self.inputs.len() > u16::MAX as usize {
            return Some("transaction must have 1 to 65535 inputs");
        }
        if self.outputs.is_empty() || self.outputs.len() > u16::MAX as usize {
            return Some("transaction must have 1 to 65535 outputs");
        }
        if self.witnesses.len() != self.inputs.len() {
            return Some("transaction must have one witness per input");
        }
        if self.encoded_len() > MAX_TX_BYTES {
            return Some("transaction too large");
        }
        let mut seen: Vec<&OutPoint> = self.inputs.iter().collect();
        seen.sort_unstable();
        if seen.windows(2).any(|w| match w {
            [a, b] => a == b,
            _ => false,
        }) {
            return Some("duplicate input");
        }
        if let Some(m) = self.outputs.iter().find_map(TxOut::bound_broken) {
            return Some(m);
        }
        match self.output_value() {
            Some(v) if v <= MAX_SUPPLY => {}
            _ => return Some("output values above the maximum supply"),
        }
        let n_out = self.outputs.len();
        self.witnesses
            .iter()
            .enumerate()
            .find_map(|(i, w)| w.bound_broken(i, n_out))
    }

    /// Checks every context-free rule on a transaction built in memory:
    /// exactly the transactions that pass are the ones
    /// [`Transaction::from_bytes`] can return.
    pub fn check_bounds(&self) -> Result<()> {
        match self.bound_broken() {
            Some(m) => Err(CoreError::Invalid(m)),
            None => Ok(()),
        }
    }

    /// Strict decoding: rejects truncation, trailing bytes and everything
    /// outside the bounds of section 5.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        if b.len() > MAX_TX_BYTES {
            return Err(CoreError::Decode("transaction too large"));
        }
        let mut r = Reader::new(b);
        let version = r.u16()?;
        if version != TX_VERSION {
            return Err(CoreError::Decode("unsupported transaction version"));
        }
        let n_in = r.u16()? as usize;
        if n_in == 0 {
            return Err(CoreError::Decode("transaction must have 1 to 65535 inputs"));
        }
        if r.remaining() / OUTPOINT_LEN < n_in {
            return Err(CoreError::Decode("unexpected end of input"));
        }
        let mut inputs = Vec::with_capacity(n_in);
        for _ in 0..n_in {
            inputs.push(OutPoint::decode(&mut r)?);
        }
        let n_out = r.u16()? as usize;
        if n_out == 0 {
            return Err(CoreError::Decode(
                "transaction must have 1 to 65535 outputs",
            ));
        }
        // Every output takes at least two bytes.
        if r.remaining() / 2 < n_out {
            return Err(CoreError::Decode("unexpected end of input"));
        }
        let mut outputs = Vec::with_capacity(n_out);
        for _ in 0..n_out {
            outputs.push(TxOut::decode(&mut r)?);
        }
        if r.remaining() / MIN_WITNESS_LEN < n_in {
            return Err(CoreError::Decode("unexpected end of input"));
        }
        let mut witnesses = Vec::with_capacity(n_in);
        for _ in 0..n_in {
            witnesses.push(Witness::decode(&mut r)?);
        }
        r.finish()?;
        let tx = Self {
            version,
            inputs,
            outputs,
            witnesses,
        };
        match tx.bound_broken() {
            Some(m) => Err(CoreError::Decode(m)),
            None => Ok(tx),
        }
    }
}
