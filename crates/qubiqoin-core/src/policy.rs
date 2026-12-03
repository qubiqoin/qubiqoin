//! QScript v1: a declarative, typed spending policy (specification section 4;
//! rationale in `docs/decisions/0001-qscript-is-a-typed-policy.md`).
//!
//! A policy is one to eight branches. Every branch is a k-of-n signature
//! threshold with `k >= 1`, plus optional conditions: a hash lock, an absolute
//! height, an absolute time and a relative height. There is no interpreter,
//! no opcode and no way to write a branch without a threshold, so a spend
//! without paired post-quantum authorization cannot be expressed.
//!
//! A policy has exactly one encoding: keys within a branch and branches within
//! a policy are strictly ascending. [`Policy`] can only be constructed in that
//! canonical form, so [`Policy::encode`] and [`Policy::commitment`] are the
//! same for everyone who describes the same contract.

use crate::codec::{Reader, Writer};
use crate::params::{MAX_BRANCHES, MAX_KEYS_PER_BRANCH, MAX_POLICY_BYTES};
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged;

pub const POLICY_VERSION: u8 = 1;

/// Branch flag bit 0: the branch has a hash lock.
pub const FLAG_HASHLOCK: u8 = 0x01;
/// Branch flag bit 1: the branch has an absolute height condition.
pub const FLAG_AFTER_HEIGHT: u8 = 0x02;
/// Branch flag bit 2: the branch has an absolute time condition.
pub const FLAG_AFTER_TIME: u8 = 0x04;
/// Branch flag bit 3: the branch has a relative height condition.
pub const FLAG_OLDER: u8 = 0x08;
/// Branch flag bits 4-7 are reserved and must be zero.
pub const FLAG_RESERVED: u8 = 0xf0;

/// `commitment = H("Qubiqoin/policy/v1", Policy)` of the policy bytes carried
/// by a witness. The bytes are hashed as they are; whether they are a
/// canonical policy is a separate check ([`Policy::decode`]).
pub fn policy_commitment(policy_bytes: &[u8]) -> Hash32 {
    tagged(domains::POLICY, policy_bytes)
}

/// One way to spend: `k` of the listed keys, plus optional conditions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// Number of participant authorizations required (`1 <= k <= n`).
    pub k: u8,
    /// Key ids (`H("Qubiqoin/keybundle/v1", KeyBundle)`) of the participants,
    /// strictly ascending as byte strings; `1 <= n <= 16`.
    pub keys: Vec<Hash32>,
    /// The witness must carry a 32-byte preimage `s` with `SHA-256(s)` equal
    /// to this value.
    pub hashlock: Option<Hash32>,
    /// Spendable in blocks at this height or later (`>= 1`).
    pub after_height: Option<u64>,
    /// Spendable when the parent median-time-past is at least this (`>= 1`).
    pub after_time: Option<u64>,
    /// Spendable this many blocks after the spent output was created (`>= 1`).
    pub older: Option<u32>,
}

impl Branch {
    /// A plain `k`-of-`keys` threshold. The keys are put in canonical order.
    pub fn threshold(k: u8, keys: &[Hash32]) -> Self {
        let mut keys = keys.to_vec();
        keys.sort_unstable();
        Self {
            k,
            keys,
            hashlock: None,
            after_height: None,
            after_time: None,
            older: None,
        }
    }
    pub fn with_hashlock(mut self, hashlock: Hash32) -> Self {
        self.hashlock = Some(hashlock);
        self
    }
    pub fn with_after_height(mut self, height: u64) -> Self {
        self.after_height = Some(height);
        self
    }
    pub fn with_after_time(mut self, time: u64) -> Self {
        self.after_time = Some(time);
        self
    }
    pub fn with_older(mut self, blocks: u32) -> Self {
        self.older = Some(blocks);
        self
    }

    /// The flags byte of the encoding.
    pub fn flags(&self) -> u8 {
        (if self.hashlock.is_some() {
            FLAG_HASHLOCK
        } else {
            0
        }) | (if self.after_height.is_some() {
            FLAG_AFTER_HEIGHT
        } else {
            0
        }) | (if self.after_time.is_some() {
            FLAG_AFTER_TIME
        } else {
            0
        }) | (if self.older.is_some() { FLAG_OLDER } else { 0 })
    }

    /// Position of `key_id` among the branch's keys.
    pub fn key_index(&self, key_id: &Hash32) -> Option<u8> {
        self.keys
            .iter()
            .position(|k| k == key_id)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// The first rule of section 4 this branch breaks, if any.
    fn rule_broken(&self) -> Option<&'static str> {
        let n = self.keys.len();
        if n == 0 || n > MAX_KEYS_PER_BRANCH {
            return Some("branch must have 1 to 16 keys");
        }
        if self.k == 0 || self.k as usize > n {
            return Some("branch threshold must satisfy 1 <= k <= n");
        }
        if self.keys.windows(2).any(|w| match w {
            [a, b] => a >= b,
            _ => true,
        }) {
            return Some("branch keys must be strictly ascending");
        }
        if self.after_height == Some(0) {
            return Some("after_height must be at least 1");
        }
        if self.after_time == Some(0) {
            return Some("after_time must be at least 1");
        }
        if self.older == Some(0) {
            return Some("older must be at least 1");
        }
        None
    }

    /// Checks every per-branch rule of section 4.
    pub fn check(&self) -> Result<()> {
        match self.rule_broken() {
            Some(m) => Err(CoreError::Invalid(m)),
            None => Ok(()),
        }
    }

    pub fn encoded_len(&self) -> usize {
        3 + 32 * self.keys.len()
            + if self.hashlock.is_some() { 32 } else { 0 }
            + if self.after_height.is_some() { 8 } else { 0 }
            + if self.after_time.is_some() { 8 } else { 0 }
            + if self.older.is_some() { 4 } else { 0 }
    }

    pub fn encode(&self, w: &mut Writer) {
        w.u8(self.flags()).u8(self.k).u8(self.keys.len() as u8);
        for k in &self.keys {
            w.raw(k);
        }
        if let Some(h) = &self.hashlock {
            w.raw(h);
        }
        if let Some(v) = self.after_height {
            w.u64(v);
        }
        if let Some(v) = self.after_time {
            w.u64(v);
        }
        if let Some(v) = self.older {
            w.u32(v);
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.encoded_len());
        self.encode(&mut w);
        w.0
    }

    /// Strict decoding of one branch.
    pub fn decode(r: &mut Reader) -> Result<Self> {
        let flags = r.u8()?;
        if flags & FLAG_RESERVED != 0 {
            return Err(CoreError::Decode("reserved branch flag set"));
        }
        let k = r.u8()?;
        let n = r.u8()? as usize;
        if n == 0 || n > MAX_KEYS_PER_BRANCH {
            return Err(CoreError::Decode("branch must have 1 to 16 keys"));
        }
        if k == 0 || k as usize > n {
            return Err(CoreError::Decode(
                "branch threshold must satisfy 1 <= k <= n",
            ));
        }
        let mut keys: Vec<Hash32> = Vec::with_capacity(n);
        for _ in 0..n {
            let key: Hash32 = r.array()?;
            if keys.last().is_some_and(|prev| *prev >= key) {
                return Err(CoreError::Decode("branch keys must be strictly ascending"));
            }
            keys.push(key);
        }
        let hashlock = if flags & FLAG_HASHLOCK != 0 {
            Some(r.array()?)
        } else {
            None
        };
        let after_height = if flags & FLAG_AFTER_HEIGHT != 0 {
            Some(r.u64()?)
        } else {
            None
        };
        let after_time = if flags & FLAG_AFTER_TIME != 0 {
            Some(r.u64()?)
        } else {
            None
        };
        let older = if flags & FLAG_OLDER != 0 {
            Some(r.u32()?)
        } else {
            None
        };
        let b = Self {
            k,
            keys,
            hashlock,
            after_height,
            after_time,
            older,
        };
        match b.rule_broken() {
            Some(m) => Err(CoreError::Decode(m)),
            None => Ok(b),
        }
    }
}

/// A canonical policy. It cannot be constructed in any other form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    branches: Vec<Branch>,
}

impl Policy {
    /// Builds a policy from branches given in any order. The branches are put
    /// in canonical order (ascending by their encoded bytes), so the index of
    /// a branch in the policy may differ from its position in `branches`: use
    /// [`Policy::branch_index`]. Every rule of section 4 is enforced; equal
    /// branches are rejected.
    pub fn new(branches: Vec<Branch>) -> Result<Self> {
        if branches.is_empty() || branches.len() > MAX_BRANCHES {
            return Err(CoreError::Invalid("policy must have 1 to 8 branches"));
        }
        let mut keyed: Vec<(Vec<u8>, Branch)> = Vec::with_capacity(branches.len());
        for b in branches {
            b.check()?;
            keyed.push((b.to_bytes(), b));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        if keyed.windows(2).any(|w| match w {
            [a, b] => a.0 >= b.0,
            _ => true,
        }) {
            return Err(CoreError::Invalid("policy has two equal branches"));
        }
        Ok(Self {
            branches: keyed.into_iter().map(|(_, b)| b).collect(),
        })
    }

    pub fn branches(&self) -> &[Branch] {
        &self.branches
    }

    /// Branch number `index`, as a witness selects it.
    pub fn branch(&self, index: u8) -> Option<&Branch> {
        self.branches.get(index as usize)
    }

    /// Index of `branch` in the canonical order.
    pub fn branch_index(&self, branch: &Branch) -> Option<u8> {
        self.branches
            .iter()
            .position(|b| b == branch)
            .and_then(|i| u8::try_from(i).ok())
    }

    pub fn encoded_len(&self) -> usize {
        2 + self.branches.iter().map(Branch::encoded_len).sum::<usize>()
    }

    /// The one canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.encoded_len());
        w.u8(POLICY_VERSION).u8(self.branches.len() as u8);
        for b in &self.branches {
            b.encode(&mut w);
        }
        w.0
    }

    /// Strict canonical decoding: enforces every rule of section 4 and
    /// rejects truncation and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_POLICY_BYTES {
            return Err(CoreError::Decode("policy too large"));
        }
        let mut r = Reader::new(bytes);
        if r.u8()? != POLICY_VERSION {
            return Err(CoreError::Decode("unsupported policy version"));
        }
        let n = r.u8()? as usize;
        if n == 0 || n > MAX_BRANCHES {
            return Err(CoreError::Decode("policy must have 1 to 8 branches"));
        }
        let mut branches = Vec::with_capacity(n);
        let mut prev: &[u8] = &[];
        for i in 0..n {
            let start = r.position();
            let b = Branch::decode(&mut r)?;
            let enc = bytes
                .get(start..r.position())
                .ok_or(CoreError::Decode("unexpected end of input"))?;
            if i > 0 && prev >= enc {
                return Err(CoreError::Decode("branches must be strictly ascending"));
            }
            prev = enc;
            branches.push(b);
        }
        r.finish()?;
        Ok(Self { branches })
    }

    /// `H("Qubiqoin/policy/v1", Policy)`: what an output commits to and what
    /// an address encodes.
    pub fn commitment(&self) -> Hash32 {
        policy_commitment(&self.encode())
    }

    // ---- Standard templates (all are ordinary policies) ----

    /// Single owner: one branch, 1-of-1.
    pub fn single(key: Hash32) -> Result<Self> {
        Self::new(vec![Branch::threshold(1, &[key])])
    }

    /// Multisig: one branch, k-of-n.
    pub fn multisig(k: u8, keys: &[Hash32]) -> Result<Self> {
        Self::new(vec![Branch::threshold(k, keys)])
    }

    /// Timelocked savings: k-of-n, spendable from block height `after_height`.
    pub fn timelock_height(k: u8, keys: &[Hash32], after_height: u64) -> Result<Self> {
        Self::new(vec![
            Branch::threshold(k, keys).with_after_height(after_height),
        ])
    }

    /// Timelocked savings: k-of-n, spendable once the median-time-past
    /// reaches `after_time`.
    pub fn timelock_time(k: u8, keys: &[Hash32], after_time: u64) -> Result<Self> {
        Self::new(vec![Branch::threshold(k, keys).with_after_time(after_time)])
    }

    /// Escrow: one branch, 2-of-3 (buyer, seller, arbiter).
    pub fn escrow(a: Hash32, b: Hash32, arbiter: Hash32) -> Result<Self> {
        Self::multisig(2, &[a, b, arbiter])
    }

    /// Inheritance: the owner can always spend; the heir can spend once the
    /// output is `older` blocks old.
    pub fn inheritance(owner: Hash32, heir: Hash32, older: u32) -> Result<Inheritance> {
        let owner_b = Branch::threshold(1, &[owner]);
        let heir_b = Branch::threshold(1, &[heir]).with_older(older);
        Inheritance::build(owner_b, heir_b)
    }

    /// Inheritance with an absolute height instead of a relative delay.
    pub fn inheritance_at_height(
        owner: Hash32,
        heir: Hash32,
        after_height: u64,
    ) -> Result<Inheritance> {
        let owner_b = Branch::threshold(1, &[owner]);
        let heir_b = Branch::threshold(1, &[heir]).with_after_height(after_height);
        Inheritance::build(owner_b, heir_b)
    }

    /// Hash time-locked contract: the recipient claims with the preimage of
    /// `hashlock`; the owner takes the coins back from height `refund_height`.
    pub fn htlc(
        recipient: Hash32,
        owner: Hash32,
        hashlock: Hash32,
        refund_height: u64,
    ) -> Result<Htlc> {
        let claim = Branch::threshold(1, &[recipient]).with_hashlock(hashlock);
        let refund = Branch::threshold(1, &[owner]).with_after_height(refund_height);
        let policy = Self::new(vec![claim.clone(), refund.clone()])?;
        let missing = CoreError::Invalid("policy has two equal branches");
        Ok(Htlc {
            claim_branch: policy.branch_index(&claim).ok_or(missing.clone())?,
            refund_branch: policy.branch_index(&refund).ok_or(missing)?,
            policy,
        })
    }
}

/// An inheritance policy and the indexes of its two branches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inheritance {
    pub policy: Policy,
    pub owner_branch: u8,
    pub heir_branch: u8,
}

impl Inheritance {
    fn build(owner: Branch, heir: Branch) -> Result<Self> {
        let policy = Policy::new(vec![owner.clone(), heir.clone()])?;
        let missing = CoreError::Invalid("policy has two equal branches");
        Ok(Self {
            owner_branch: policy.branch_index(&owner).ok_or(missing.clone())?,
            heir_branch: policy.branch_index(&heir).ok_or(missing)?,
            policy,
        })
    }
}

/// A hash time-locked contract and the indexes of its two branches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Htlc {
    pub policy: Policy,
    pub claim_branch: u8,
    pub refund_branch: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(i: u8) -> Hash32 {
        [i; 32]
    }

    #[test]
    fn single_owner_encoding_by_hand() {
        let p = Policy::single(key(7)).unwrap();
        let mut want = vec![1u8, 1, 0, 1, 1];
        want.extend_from_slice(&[7; 32]);
        assert_eq!(p.encode(), want);
        assert_eq!(p.encoded_len(), 37);
        assert_eq!(p.commitment(), tagged("Qubiqoin/policy/v1", &want));
        assert_eq!(policy_commitment(&want), p.commitment());
        assert_eq!(Policy::decode(&want).unwrap(), p);
    }

    #[test]
    fn full_branch_encoding_by_hand() {
        let b = Branch::threshold(2, &[key(9), key(3), key(5)])
            .with_hashlock([0xaa; 32])
            .with_after_height(0x0102_0304_0506_0708)
            .with_after_time(2)
            .with_older(0x0a0b_0c0d);
        let p = Policy::new(vec![b.clone()]).unwrap();
        let mut want = vec![1u8, 1, 0x0f, 2, 3];
        want.extend_from_slice(&[3; 32]);
        want.extend_from_slice(&[5; 32]);
        want.extend_from_slice(&[9; 32]);
        want.extend_from_slice(&[0xaa; 32]);
        want.extend_from_slice(&[8, 7, 6, 5, 4, 3, 2, 1]);
        want.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
        want.extend_from_slice(&[0x0d, 0x0c, 0x0b, 0x0a]);
        assert_eq!(p.encode(), want);
        assert_eq!(b.encoded_len(), want.len() - 2);
        assert_eq!(Policy::decode(&want).unwrap(), p);
        assert_eq!(p.branch(0).unwrap().key_index(&key(5)), Some(1));
        assert_eq!(p.branch(0).unwrap().key_index(&key(4)), None);
        assert!(p.branch(1).is_none());
    }

    #[test]
    fn templates() {
        let (a, b, c) = (key(1), key(2), key(3));
        let m = Policy::multisig(2, &[c, a, b]).unwrap();
        assert_eq!(m.branches().len(), 1);
        assert_eq!(m.branches()[0].keys, vec![a, b, c]);
        assert_eq!(m.branches()[0].k, 2);
        assert_eq!(Policy::escrow(b, c, a).unwrap(), m);
        // The same contract described in another order has the same commitment.
        assert_eq!(
            Policy::multisig(2, &[a, b, c]).unwrap().commitment(),
            m.commitment()
        );
        let t = Policy::timelock_height(1, &[a], 500).unwrap();
        assert_eq!(t.branches()[0].after_height, Some(500));
        let t = Policy::timelock_time(1, &[a], 1_800_000_000).unwrap();
        assert_eq!(t.branches()[0].after_time, Some(1_800_000_000));

        let inh = Policy::inheritance(a, b, 1000).unwrap();
        assert_eq!(inh.policy.branches().len(), 2);
        let owner = inh.policy.branch(inh.owner_branch).unwrap();
        let heir = inh.policy.branch(inh.heir_branch).unwrap();
        assert_eq!((owner.keys.as_slice(), owner.older), (&[a][..], None));
        assert_eq!((heir.keys.as_slice(), heir.older), (&[b][..], Some(1000)));
        assert_ne!(inh.owner_branch, inh.heir_branch);
        let inh = Policy::inheritance_at_height(a, b, 77).unwrap();
        assert_eq!(
            inh.policy.branch(inh.heir_branch).unwrap().after_height,
            Some(77)
        );

        let h = Policy::htlc(a, b, [0x55; 32], 900).unwrap();
        let claim = h.policy.branch(h.claim_branch).unwrap();
        let refund = h.policy.branch(h.refund_branch).unwrap();
        assert_eq!(claim.keys, vec![a]);
        assert_eq!(claim.hashlock, Some([0x55; 32]));
        assert_eq!(claim.after_height, None);
        assert_eq!(refund.keys, vec![b]);
        assert_eq!(refund.hashlock, None);
        assert_eq!(refund.after_height, Some(900));
        // Every template round-trips through its canonical encoding.
        for p in [&m, &t, &inh.policy, &h.policy] {
            assert_eq!(&Policy::decode(&p.encode()).unwrap(), p);
            assert_eq!(p.encode().len(), p.encoded_len());
        }
    }

    #[test]
    fn construction_enforces_every_rule() {
        let inv = |m| Err::<Policy, _>(CoreError::Invalid(m));
        assert_eq!(Policy::new(vec![]), inv("policy must have 1 to 8 branches"));
        let nine: Vec<Branch> = (1..=9).map(|i| Branch::threshold(1, &[key(i)])).collect();
        assert_eq!(Policy::new(nine), inv("policy must have 1 to 8 branches"));
        let eight: Vec<Branch> = (1..=8).map(|i| Branch::threshold(1, &[key(i)])).collect();
        assert!(Policy::new(eight).is_ok());
        assert_eq!(
            Policy::multisig(0, &[key(1)]),
            inv("branch threshold must satisfy 1 <= k <= n")
        );
        assert_eq!(
            Policy::multisig(2, &[key(1)]),
            inv("branch threshold must satisfy 1 <= k <= n")
        );
        assert_eq!(
            Policy::multisig(1, &[]),
            inv("branch must have 1 to 16 keys")
        );
        let seventeen: Vec<Hash32> = (1..=17).map(key).collect();
        assert_eq!(
            Policy::multisig(1, &seventeen),
            inv("branch must have 1 to 16 keys")
        );
        assert!(Policy::multisig(16, &seventeen[..16]).is_ok());
        assert_eq!(
            Policy::multisig(1, &[key(1), key(1)]),
            inv("branch keys must be strictly ascending")
        );
        // Keys out of order in a hand-built branch.
        let mut b = Branch::threshold(1, &[key(1), key(2)]);
        b.keys.swap(0, 1);
        assert_eq!(
            Policy::new(vec![b]),
            inv("branch keys must be strictly ascending")
        );
        assert_eq!(
            Policy::timelock_height(1, &[key(1)], 0),
            inv("after_height must be at least 1")
        );
        assert_eq!(
            Policy::timelock_time(1, &[key(1)], 0),
            inv("after_time must be at least 1")
        );
        assert_eq!(
            Policy::inheritance(key(1), key(2), 0).map(|i| i.policy),
            inv("older must be at least 1")
        );
        assert_eq!(
            Policy::new(vec![
                Branch::threshold(1, &[key(1)]),
                Branch::threshold(1, &[key(1)])
            ]),
            inv("policy has two equal branches")
        );
        // Branches are sorted by their encoding, whatever order they are given in.
        let x = Branch::threshold(1, &[key(9)]);
        let y = Branch::threshold(1, &[key(1)]).with_older(5);
        let p = Policy::new(vec![y.clone(), x.clone()]).unwrap();
        assert_eq!(p, Policy::new(vec![x.clone(), y.clone()]).unwrap());
        // Flags byte 0 sorts before flags byte 8.
        assert_eq!(p.branch_index(&x), Some(0));
        assert_eq!(p.branch_index(&y), Some(1));
        assert_eq!(p.branch_index(&Branch::threshold(1, &[key(2)])), None);
    }

    /// Bytes of a policy with the given raw branches (no checks).
    fn raw_policy(version: u8, branches: &[Vec<u8>]) -> Vec<u8> {
        let mut v = vec![version, branches.len() as u8];
        for b in branches {
            v.extend_from_slice(b);
        }
        v
    }

    fn raw_branch(flags: u8, k: u8, keys: &[Hash32], tail: &[u8]) -> Vec<u8> {
        let mut v = vec![flags, k, keys.len() as u8];
        for key in keys {
            v.extend_from_slice(key);
        }
        v.extend_from_slice(tail);
        v
    }

    #[test]
    fn decoding_enforces_every_rule() {
        let dec = |m| Err::<Policy, _>(CoreError::Decode(m));
        let one = raw_branch(0, 1, &[key(1)], &[]);
        assert!(Policy::decode(&raw_policy(1, std::slice::from_ref(&one))).is_ok());
        // Version.
        for v in [0u8, 2, 255] {
            assert_eq!(
                Policy::decode(&raw_policy(v, std::slice::from_ref(&one))),
                dec("unsupported policy version")
            );
        }
        // Number of branches.
        assert_eq!(
            Policy::decode(&[1, 0]),
            dec("policy must have 1 to 8 branches")
        );
        let many: Vec<Vec<u8>> = (1..=9).map(|i| raw_branch(0, 1, &[key(i)], &[])).collect();
        assert_eq!(
            Policy::decode(&raw_policy(1, &many)),
            dec("policy must have 1 to 8 branches")
        );
        assert!(Policy::decode(&raw_policy(1, &many[..8])).is_ok());
        // Reserved flag bits, one at a time.
        for bit in 4..8 {
            assert_eq!(
                Policy::decode(&raw_policy(1, &[raw_branch(1 << bit, 1, &[key(1)], &[])])),
                dec("reserved branch flag set")
            );
        }
        // k and n.
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 0, &[key(1)], &[])])),
            dec("branch threshold must satisfy 1 <= k <= n")
        );
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 2, &[key(1)], &[])])),
            dec("branch threshold must satisfy 1 <= k <= n")
        );
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 0, &[], &[])])),
            dec("branch must have 1 to 16 keys")
        );
        let seventeen: Vec<Hash32> = (1..=17).map(key).collect();
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 1, &seventeen, &[])])),
            dec("branch must have 1 to 16 keys")
        );
        assert!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 16, &seventeen[..16], &[])])).is_ok()
        );
        // Key order: equal and descending.
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 1, &[key(2), key(2)], &[])])),
            dec("branch keys must be strictly ascending")
        );
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 1, &[key(2), key(1)], &[])])),
            dec("branch keys must be strictly ascending")
        );
        // Keys compare as byte strings: the first byte is the most significant.
        let mut lo = [0u8; 32];
        lo[31] = 0xff;
        let mut hi = [0u8; 32];
        hi[0] = 1;
        assert!(Policy::decode(&raw_policy(1, &[raw_branch(0, 1, &[lo, hi], &[])])).is_ok());
        assert_eq!(
            Policy::decode(&raw_policy(1, &[raw_branch(0, 1, &[hi, lo], &[])])),
            dec("branch keys must be strictly ascending")
        );
        // Zero conditions.
        assert_eq!(
            Policy::decode(&raw_policy(
                1,
                &[raw_branch(FLAG_AFTER_HEIGHT, 1, &[key(1)], &[0; 8])]
            )),
            dec("after_height must be at least 1")
        );
        assert_eq!(
            Policy::decode(&raw_policy(
                1,
                &[raw_branch(FLAG_AFTER_TIME, 1, &[key(1)], &[0; 8])]
            )),
            dec("after_time must be at least 1")
        );
        assert_eq!(
            Policy::decode(&raw_policy(
                1,
                &[raw_branch(FLAG_OLDER, 1, &[key(1)], &[0; 4])]
            )),
            dec("older must be at least 1")
        );
        // A hash lock of zero bytes is a hash lock like any other.
        assert!(
            Policy::decode(&raw_policy(
                1,
                &[raw_branch(FLAG_HASHLOCK, 1, &[key(1)], &[0; 32])]
            ))
            .is_ok()
        );
        // Branch order: equal and descending.
        let two = raw_branch(0, 1, &[key(2)], &[]);
        assert!(Policy::decode(&raw_policy(1, &[one.clone(), two.clone()])).is_ok());
        assert_eq!(
            Policy::decode(&raw_policy(1, &[two.clone(), one.clone()])),
            dec("branches must be strictly ascending")
        );
        assert_eq!(
            Policy::decode(&raw_policy(1, &[one.clone(), one.clone()])),
            dec("branches must be strictly ascending")
        );
        // Trailing bytes and truncation.
        let good = raw_policy(1, &[one.clone(), two]);
        let mut long = good.clone();
        long.push(0);
        assert_eq!(Policy::decode(&long), dec("trailing bytes"));
        for cut in 0..good.len() {
            assert_eq!(
                Policy::decode(&good[..cut]),
                dec("unexpected end of input"),
                "cut at {cut}"
            );
        }
        // Larger than any policy can be.
        assert_eq!(
            Policy::decode(&vec![1u8; MAX_POLICY_BYTES + 1]),
            dec("policy too large")
        );
    }

    #[test]
    fn largest_policy_is_exactly_the_limit() {
        let keys: Vec<Hash32> = (1..=16).map(key).collect();
        let branches: Vec<Branch> = (1..=8u8)
            .map(|i| {
                Branch::threshold(16, &keys)
                    .with_hashlock([i; 32])
                    .with_after_height(1)
                    .with_after_time(1)
                    .with_older(1)
            })
            .collect();
        let p = Policy::new(branches).unwrap();
        let bytes = p.encode();
        assert_eq!(bytes.len(), MAX_POLICY_BYTES);
        assert_eq!(Policy::decode(&bytes).unwrap(), p);
    }

    /// No branch can be written without a threshold: for every flags byte and
    /// every k, n pair the decoder accepts only `1 <= k <= n`.
    #[test]
    fn no_branch_without_a_threshold() {
        let keys: Vec<Hash32> = (1..=16).map(key).collect();
        for flags in 0u8..16 {
            let tail_len = (if flags & 1 != 0 { 32 } else { 0 })
                + (if flags & 2 != 0 { 8 } else { 0 })
                + (if flags & 4 != 0 { 8 } else { 0 })
                + (if flags & 8 != 0 { 4 } else { 0 });
            let tail = vec![1u8; tail_len];
            for n in 0..=16usize {
                for k in 0..=17u8 {
                    let bytes = raw_policy(1, &[raw_branch(flags, k, &keys[..n], &tail)]);
                    let ok = Policy::decode(&bytes).is_ok();
                    assert_eq!(ok, k >= 1 && (k as usize) <= n, "flags {flags} k {k} n {n}");
                    if ok {
                        let p = Policy::decode(&bytes).unwrap();
                        assert!(p.branches().iter().all(|b| b.k >= 1 && !b.keys.is_empty()));
                        assert_eq!(p.encode(), bytes);
                    }
                }
            }
        }
    }
}
