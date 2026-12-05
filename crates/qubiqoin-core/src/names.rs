//! Q-ID names (specification section 9).
//!
//! Q-ID is part of consensus. It is not a token and not a contract. For every
//! name the chain state holds at most one [`NameRecord`]. A record is changed
//! only by a transaction that spends the record's outpoint, so every update,
//! renewal and transfer is authorized by the owner's policy with PQ-DUAL-v1
//! like any other spend. There is no other authority over names.
//!
//! [`check_name_ops`] is the pure state transition: given a transaction, the
//! outputs it spends and a lookup of current records, it decides whether the
//! transaction's name operations are valid and what the new record is.

use crate::consensus::Utxo;
use crate::params::{
    ChainParams, NAME_FEE_LEN_3, NAME_FEE_LEN_4, NAME_FEE_LEN_5_PLUS, NAME_MAX_LEN, NAME_MIN_LEN,
};
use crate::tx::{NameOp, OutPoint, Transaction, TxOut};
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged_parts;

/// Whether `name` is a name (section 9.1): 3 to 32 bytes from `a-z`, `0-9`
/// and `-`; the first and last byte are not `-`; `--` does not occur.
pub fn is_valid_name(name: &[u8]) -> bool {
    if !(NAME_MIN_LEN..=NAME_MAX_LEN).contains(&name.len()) {
        return false;
    }
    if !name
        .iter()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
    {
        return false;
    }
    if name.first() == Some(&b'-') || name.last() == Some(&b'-') {
        return false;
    }
    !name.windows(2).any(|w| w == b"--")
}

/// The pre-commitment of one registration, which a NAME_COMMIT output
/// publishes as its `commit_hash` (specification section 9.3):
///
/// `HP("Qubiqoin/qid/commit/v1", name, salt, owner, target, committer)`
///
/// * `owner`: the `commitment` of the future NAME output, the policy that
///   will own the name;
/// * `target`: the `target` of the future NAME output, what the name will
///   resolve to;
/// * `committer`: the `commitment` of the NAME_COMMIT output itself, the
///   policy that controls it.
///
/// It binds everything the registrant chooses and the output that carries
/// it. A third party can copy the 32 bytes into an output of its own, but a
/// copy matches a registration only when its controlling commitment is
/// `committer`, and then only that policy can spend it; and whoever spends
/// it can only produce the registration with this owner and this target
/// (audit finding QBQ-C-1, decision 0003).
pub fn registration_commit_hash(
    name: &[u8],
    salt: &[u8; 32],
    owner: &Hash32,
    target: &Hash32,
    committer: &Hash32,
) -> Hash32 {
    tagged_parts(domains::QID_COMMIT, &[name, salt, owner, target, committer])
}

/// Fee in qubit for registering or renewing a name of `len` bytes.
pub fn name_fee_for_len(len: usize) -> u64 {
    match len {
        0..=3 => NAME_FEE_LEN_3,
        4 => NAME_FEE_LEN_4,
        _ => NAME_FEE_LEN_5_PLUS,
    }
}

/// `name_fee(tx)` of section 9.4: 0 unless the transaction has a NAME output
/// with `op` REGISTER or RENEW, else the fee for the name's length.
pub fn name_fee(tx: &Transaction) -> u64 {
    tx.outputs
        .iter()
        .filter_map(|o| match o {
            TxOut::Name { op, name, .. } if !matches!(op, NameOp::Update) => {
                Some(name_fee_for_len(name.len()))
            }
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// The chain state of one name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameRecord {
    /// The NAME output that currently holds the name.
    pub outpoint: OutPoint,
    /// Last height at which the record is active.
    pub expiry: u64,
    /// Height of the registration.
    pub registered: u64,
}

impl NameRecord {
    /// Active at height `h`: `h <= expiry`.
    pub fn is_active(&self, height: u64) -> bool {
        height <= self.expiry
    }
    /// Live at height `h`: `h <= expiry + GRACE`.
    pub fn is_live(&self, height: u64, grace: u64) -> bool {
        height <= self.expiry.saturating_add(grace)
    }
    pub fn to_bytes(&self) -> [u8; 52] {
        let mut b = [0u8; 52];
        b[..36].copy_from_slice(&self.outpoint.to_bytes());
        b[36..44].copy_from_slice(&self.expiry.to_le_bytes());
        b[44..].copy_from_slice(&self.registered.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let b: &[u8; 52] = b.try_into().ok()?;
        Some(Self {
            outpoint: OutPoint::from_bytes(&b[..36]).ok()?,
            expiry: u64::from_le_bytes(b[36..44].try_into().ok()?),
            registered: u64::from_le_bytes(b[44..].try_into().ok()?),
        })
    }
}

/// The change one transaction (or one block) makes to one name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameChange {
    pub name: Vec<u8>,
    /// The record before (none: the name was never registered).
    pub old: Option<NameRecord>,
    /// The record after.
    pub new: NameRecord,
}

/// Validates the name operations of `tx` in a block at `height` (sections
/// 9.2 and 9.3) and returns the resulting record change, if any.
///
/// * `txid` is the id of `tx` (the new record's outpoint refers to it).
/// * `spent[j]` is the output input `j` spends, with its creation height.
/// * `record` looks up the current record of a name. An error it returns
///   (the state could not be read) is passed on unchanged.
///
/// The fee rule of section 9.4 is checked by the caller with [`name_fee`].
pub fn check_name_ops(
    p: &ChainParams,
    height: u64,
    txid: &Hash32,
    tx: &Transaction,
    spent: &[Utxo],
    record: &mut dyn FnMut(&[u8]) -> Result<Option<NameRecord>>,
) -> Result<Option<NameChange>> {
    let bad = |m| Err(CoreError::Invalid(m));
    if spent.len() != tx.inputs.len() {
        return bad("name check needs the spent output of every input");
    }

    // At most one NAME output.
    let mut name_output = None;
    for (index, out) in tx.outputs.iter().enumerate() {
        if let TxOut::Name {
            commitment,
            op,
            name,
            target,
            ..
        } = out
        {
            if name_output.is_some() {
                return bad("more than one NAME output");
            }
            name_output = Some((index, commitment, op, name, target));
        }
    }

    // At most one spent output that is the outpoint of a live record.
    let mut live: Option<(&[u8], NameRecord)> = None;
    for (input, utxo) in tx.inputs.iter().zip(spent) {
        let TxOut::Name { name, .. } = &utxo.output else {
            continue;
        };
        let Some(rec) = record(name)? else {
            continue;
        };
        if rec.outpoint == *input && rec.is_live(height, p.qid_grace) {
            if live.is_some() {
                return bad("transaction spends more than one live name record");
            }
            live = Some((name, rec));
        }
    }

    let Some((index, commitment, op, name, target)) = name_output else {
        if live.is_some() {
            return bad("live name record spent without a NAME output for it");
        }
        return Ok(None);
    };
    if !is_valid_name(name) {
        return bad("malformed name");
    }
    let outpoint = OutPoint {
        txid: *txid,
        index: u32::try_from(index).map_err(|_| CoreError::Invalid("output index out of range"))?,
    };

    match op {
        NameOp::Register { salt } => {
            if live.is_some() {
                return bad("registration spends a live name record");
            }
            if height < p.qid_open_height {
                return bad("name registration is not open yet");
            }
            let old = record(name)?;
            if old.is_some_and(|r| r.is_live(height, p.qid_grace)) {
                return bad("name is already registered");
            }
            // A NAME_COMMIT output matches when it committed to exactly this
            // registration (name, salt, owner, target) under its own
            // controlling commitment.
            let mut found = false;
            let mut too_young = false;
            let mut too_old = false;
            for utxo in spent {
                let TxOut::NameCommit {
                    commitment: committer,
                    commit_hash,
                    ..
                } = &utxo.output
                else {
                    continue;
                };
                if *commit_hash
                    != registration_commit_hash(name, salt, commitment, target, committer)
                {
                    continue;
                }
                match height.checked_sub(utxo.height) {
                    Some(age) if age < p.qid_commit_min => too_young = true,
                    Some(age) if age > p.qid_commit_max => too_old = true,
                    Some(_) => found = true,
                    None => too_young = true,
                }
            }
            if !found {
                return bad(if too_young {
                    "name commitment is too young"
                } else if too_old {
                    "name commitment is too old"
                } else {
                    "registration without a matching name commitment"
                });
            }
            let expiry = height
                .checked_add(p.qid_period)
                .ok_or(CoreError::Invalid("name expiry overflow"))?;
            Ok(Some(NameChange {
                name: name.clone(),
                old,
                new: NameRecord {
                    outpoint,
                    expiry,
                    registered: height,
                },
            }))
        }
        NameOp::Update => {
            let Some((live_name, rec)) = live else {
                return bad("name update without spending the name's record");
            };
            if live_name != name.as_slice() {
                return bad("name update without spending the name's record");
            }
            if !rec.is_active(height) {
                return bad("name update after expiry");
            }
            Ok(Some(NameChange {
                name: name.clone(),
                old: Some(rec),
                new: NameRecord {
                    outpoint,
                    expiry: rec.expiry,
                    registered: rec.registered,
                },
            }))
        }
        NameOp::Renew => {
            let Some((live_name, rec)) = live else {
                return bad("name renewal without spending the name's record");
            };
            if live_name != name.as_slice() {
                return bad("name renewal without spending the name's record");
            }
            let new_expiry = rec
                .expiry
                .max(height)
                .checked_add(p.qid_period)
                .ok_or(CoreError::Invalid("name expiry overflow"))?;
            let cap = p
                .qid_period
                .checked_mul(2)
                .ok_or(CoreError::Invalid("name expiry overflow"))?;
            // new_expiry > height always, so the subtraction cannot underflow.
            if new_expiry.saturating_sub(height) > cap {
                return bad("name renewal beyond the cap");
            }
            Ok(Some(NameChange {
                name: name.clone(),
                old: Some(rec),
                new: NameRecord {
                    outpoint,
                    expiry: new_expiry,
                    registered: rec.registered,
                },
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emission::COIN;
    use crate::params::Network;
    use crate::tx::TX_VERSION;
    use std::collections::BTreeMap;

    #[test]
    fn name_syntax() {
        for good in [
            "abc",
            "a-b",
            "a1b",
            "123",
            "alice",
            "a-b-c-d",
            "x0-9z",
            "abcdefghijklmnopqrstuvwxyz012345",
            "0123456789-abcdefghijklmnopqrstu",
        ] {
            assert!(is_valid_name(good.as_bytes()), "{good}");
        }
        for bad in [
            "",
            "a",
            "ab",
            "abcdefghijklmnopqrstuvwxyz0123456",
            "Abc",
            "abC",
            "ABC",
            "-abc",
            "abc-",
            "a--b",
            "---",
            "a.b",
            "abc.q",
            "a b",
            "a_b",
            "a\tb",
            "abc\0",
            "ab\n",
            "caf\u{e9}",
            "\u{430}\u{431}\u{432}",
            "a\u{2d0}b",
        ] {
            assert!(!is_valid_name(bad.as_bytes()), "{bad:?}");
        }
        // Every byte value: only a-z, 0-9 and '-' are name characters.
        for c in 0u8..=255 {
            let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
            assert_eq!(is_valid_name(&[b'a', c, b'a']), ok, "byte {c:#04x}");
            let edge_ok = c.is_ascii_lowercase() || c.is_ascii_digit();
            assert_eq!(is_valid_name(&[c, b'a', b'a']), edge_ok, "first {c:#04x}");
            assert_eq!(is_valid_name(&[b'a', b'a', c]), edge_ok, "last {c:#04x}");
        }
        // Lengths 0..=40 of a valid character.
        for len in 0..=40 {
            assert_eq!(is_valid_name(&vec![b'a'; len]), (3..=32).contains(&len));
        }
    }

    #[test]
    fn commit_hash_and_fees() {
        let tag = "Qubiqoin/qid/commit/v1";
        let h = registration_commit_hash(b"alice", &[1; 32], &[2; 32], &[4; 32], &[5; 32]);
        assert_eq!(
            h,
            tagged_parts(tag, &[b"alice", &[1; 32], &[2; 32], &[4; 32], &[5; 32]])
        );
        // Every part is bound: name, salt, owner, target, committer.
        let f = registration_commit_hash;
        assert_ne!(h, f(b"alicf", &[1; 32], &[2; 32], &[4; 32], &[5; 32]));
        assert_ne!(h, f(b"alice", &[3; 32], &[2; 32], &[4; 32], &[5; 32]));
        assert_ne!(h, f(b"alice", &[1; 32], &[3; 32], &[4; 32], &[5; 32]));
        assert_ne!(h, f(b"alice", &[1; 32], &[2; 32], &[3; 32], &[5; 32]));
        assert_ne!(h, f(b"alice", &[1; 32], &[2; 32], &[4; 32], &[3; 32]));
        // The parts have an order: owner, target and committer cannot be
        // exchanged for one another.
        assert_ne!(h, f(b"alice", &[1; 32], &[4; 32], &[2; 32], &[5; 32]));
        assert_ne!(h, f(b"alice", &[1; 32], &[2; 32], &[5; 32], &[4; 32]));
        assert_ne!(h, f(b"alice", &[1; 32], &[5; 32], &[4; 32], &[2; 32]));
        // The rule before QBQ-C-1 hashed three parts under the same tag. A
        // hash over three parts is never the hash over five.
        assert_ne!(h, tagged_parts(tag, &[b"alice", &[1; 32], &[2; 32]]));
        assert_ne!(
            f(b"alice", &[1; 32], &[2; 32], &[2; 32], &[2; 32]),
            tagged_parts(tag, &[b"alice", &[1; 32], &[2; 32]])
        );
        assert_eq!(name_fee_for_len(3), 50 * COIN);
        assert_eq!(name_fee_for_len(4), 10 * COIN);
        assert_eq!(name_fee_for_len(5), COIN);
        assert_eq!(name_fee_for_len(32), COIN);
        let tx = |outputs| Transaction {
            version: TX_VERSION,
            inputs: vec![],
            outputs,
            witnesses: vec![],
        };
        let name = |op, name: &[u8]| TxOut::Name {
            value: 1,
            commitment: [0; 32],
            op,
            name: name.to_vec(),
            target: [0; 32],
        };
        let pay = TxOut::Pay {
            value: 1,
            commitment: [0; 32],
        };
        assert_eq!(name_fee(&tx(vec![pay.clone()])), 0);
        assert_eq!(name_fee(&tx(vec![name(NameOp::Update, b"abc")])), 0);
        let reg = NameOp::Register { salt: [0; 32] };
        assert_eq!(
            name_fee(&tx(vec![pay.clone(), name(reg, b"abc")])),
            50 * COIN
        );
        assert_eq!(name_fee(&tx(vec![name(reg, b"abcd")])), 10 * COIN);
        assert_eq!(name_fee(&tx(vec![name(reg, b"abcde")])), COIN);
        assert_eq!(name_fee(&tx(vec![name(NameOp::Renew, b"abc")])), 50 * COIN);
        assert_eq!(
            name_fee(&tx(vec![name(NameOp::Renew, b"abcd"), pay])),
            10 * COIN
        );
        assert_eq!(name_fee(&tx(vec![name(NameOp::Renew, b"abcdefgh")])), COIN);
    }

    #[test]
    fn record_liveness_and_bytes() {
        let r = NameRecord {
            outpoint: OutPoint {
                txid: [9; 32],
                index: 3,
            },
            expiry: 100,
            registered: 40,
        };
        assert!(r.is_active(100));
        assert!(!r.is_active(101));
        assert!(r.is_live(120, 20));
        assert!(!r.is_live(121, 20));
        assert_eq!(NameRecord::from_bytes(&r.to_bytes()), Some(r));
        assert_eq!(NameRecord::from_bytes(&[0; 51]), None);
        assert_eq!(NameRecord::from_bytes(&[0; 53]), None);
        let far = NameRecord {
            expiry: u64::MAX,
            ..r
        };
        assert!(far.is_live(u64::MAX, 20));
    }

    // ---- The state transition, on devnet parameters:
    // open height 5, commit age 2..=4320, period 60, grace 20. ----

    const TXID: Hash32 = [0xee; 32];
    const OWNER: Hash32 = [0x0a; 32];
    const SALT: [u8; 32] = [0x5a; 32];
    /// What the NAME outputs of these tests resolve to.
    const TARGET: Hash32 = [0x77; 32];
    /// The commitment that controls the NAME_COMMIT outputs of these tests.
    /// It is neither the owner nor the target.
    const COMMITTER: Hash32 = [0x0c; 32];

    fn op(i: u8) -> OutPoint {
        OutPoint {
            txid: [i; 32],
            index: i as u32,
        }
    }

    /// A NAME_COMMIT output controlled by `committer` that commits to the
    /// registration of `name` with `salt` for `owner`, resolving to `target`.
    fn commit_utxo_for(
        name: &[u8],
        salt: &[u8; 32],
        owner: &Hash32,
        target: &Hash32,
        committer: &Hash32,
        height: u64,
    ) -> Utxo {
        Utxo {
            output: TxOut::NameCommit {
                value: 1,
                commitment: *committer,
                commit_hash: registration_commit_hash(name, salt, owner, target, committer),
            },
            height,
            reward: false,
        }
    }

    fn commit_utxo(name: &[u8], owner: &Hash32, height: u64) -> Utxo {
        commit_utxo_for(name, &SALT, owner, &TARGET, &COMMITTER, height)
    }

    fn name_out(op: NameOp, name: &[u8]) -> TxOut {
        TxOut::Name {
            value: 1,
            commitment: OWNER,
            op,
            name: name.to_vec(),
            target: TARGET,
        }
    }

    fn name_utxo(name: &[u8], height: u64) -> Utxo {
        Utxo {
            output: name_out(NameOp::Update, name),
            height,
            reward: false,
        }
    }

    fn pay_utxo() -> Utxo {
        Utxo {
            output: TxOut::Pay {
                value: 5,
                commitment: [1; 32],
            },
            height: 1,
            reward: false,
        }
    }

    fn run(
        height: u64,
        inputs: Vec<(OutPoint, Utxo)>,
        outputs: Vec<TxOut>,
        records: &BTreeMap<Vec<u8>, NameRecord>,
    ) -> Result<Option<NameChange>> {
        let p = Network::Devnet.params();
        let tx = Transaction {
            version: TX_VERSION,
            inputs: inputs.iter().map(|(o, _)| *o).collect(),
            outputs,
            witnesses: vec![],
        };
        let spent: Vec<Utxo> = inputs.into_iter().map(|(_, u)| u).collect();
        check_name_ops(&p, height, &TXID, &tx, &spent, &mut |n| {
            Ok(records.get(n).copied())
        })
    }

    fn inv<T>(m: &'static str) -> Result<T> {
        Err(CoreError::Invalid(m))
    }

    const REG: NameOp = NameOp::Register { salt: SALT };

    #[test]
    fn register() {
        let none = BTreeMap::new();
        let reg = |height: u64, commit_height: u64| {
            run(
                height,
                vec![(op(1), commit_utxo(b"alice", &OWNER, commit_height))],
                vec![
                    TxOut::Pay {
                        value: 1,
                        commitment: [3; 32],
                    },
                    name_out(REG, b"alice"),
                ],
                &none,
            )
        };
        // Valid: commit at 8, register at 10.
        assert_eq!(
            reg(10, 8),
            Ok(Some(NameChange {
                name: b"alice".to_vec(),
                old: None,
                new: NameRecord {
                    outpoint: OutPoint {
                        txid: TXID,
                        index: 1
                    },
                    expiry: 70,
                    registered: 10
                }
            }))
        );
        // Commit age: 0 and 1 are too young, 2 and 4320 are fine, 4321 is too old.
        assert_eq!(reg(10, 10), inv("name commitment is too young"));
        assert_eq!(reg(10, 9), inv("name commitment is too young"));
        assert!(reg(10, 8).is_ok());
        assert!(reg(5000, 5000 - 4320).is_ok());
        assert_eq!(reg(5000, 5000 - 4321), inv("name commitment is too old"));
        // A commit "from the future" (cannot happen) is never accepted.
        assert_eq!(reg(10, 11), inv("name commitment is too young"));
        // Open height 5: height 4 is too early even with a valid commit age.
        assert_eq!(reg(4, 2), inv("name registration is not open yet"));
        assert!(reg(5, 3).is_ok());

        // No commit at all, a commit for another name, salt or owner.
        let with_input = |utxo: Utxo| {
            run(
                10,
                vec![(op(1), utxo)],
                vec![name_out(REG, b"alice")],
                &none,
            )
        };
        let missing = "registration without a matching name commitment";
        assert_eq!(with_input(pay_utxo()), inv(missing));
        assert_eq!(with_input(commit_utxo(b"alicf", &OWNER, 8)), inv(missing));
        assert_eq!(
            with_input(commit_utxo(b"alice", &[0x0b; 32], 8)),
            inv(missing)
        );
        let other_salt = commit_utxo_for(b"alice", &[0x5b; 32], &OWNER, &TARGET, &COMMITTER, 8);
        assert_eq!(with_input(other_salt), inv(missing));
        // The policy that controls the NAME_COMMIT output need not be the
        // future owner: here it is a third commitment.
        assert_ne!(COMMITTER, OWNER);
        assert!(with_input(commit_utxo(b"alice", &OWNER, 8)).is_ok());
        // A valid commit among several inputs is found; a too-young twin does not spoil it.
        assert!(
            run(
                10,
                vec![
                    (op(1), pay_utxo()),
                    (op(2), commit_utxo(b"alice", &OWNER, 9)),
                    (op(3), commit_utxo(b"alice", &OWNER, 8)),
                ],
                vec![name_out(REG, b"alice")],
                &none
            )
            .is_ok()
        );

        // Malformed names.
        for bad in [
            &b"Alice"[..],
            b"al",
            b"-alice",
            b"alice-",
            b"al--ice",
            &[0xc3, 0xa9, b'a', b'b'],
            &[b'a'; 33],
        ] {
            assert_eq!(
                run(
                    10,
                    vec![(op(1), commit_utxo(bad, &OWNER, 8))],
                    vec![name_out(REG, bad)],
                    &none
                ),
                inv("malformed name"),
                "{bad:?}"
            );
        }
    }

    /// QBQ-C-1: the pre-commitment binds the target and the commitment that
    /// controls the NAME_COMMIT output, so a copy of the 32 bytes is of no
    /// use to a third party.
    #[test]
    fn the_pre_commitment_binds_target_and_committer() {
        let none = BTreeMap::new();
        let missing = "registration without a matching name commitment";
        let attacker: Hash32 = [0xa7; 32];
        let register = |utxo: Utxo, owner: Hash32, target: Hash32| {
            run(
                10,
                vec![(op(1), utxo)],
                vec![TxOut::Name {
                    value: 1,
                    commitment: owner,
                    op: REG,
                    name: b"alice".to_vec(),
                    target,
                }],
                &none,
            )
        };
        // The registrant's own commitment registers what it committed to.
        let honest = commit_utxo(b"alice", &OWNER, 8);
        assert!(register(honest.clone(), OWNER, TARGET).is_ok());
        // ... and nothing else: not another target (the defect of QBQ-C-1),
        // not another owner, not owner and target exchanged.
        assert_eq!(register(honest.clone(), OWNER, attacker), inv(missing));
        assert_eq!(register(honest.clone(), attacker, TARGET), inv(missing));
        assert_eq!(register(honest.clone(), TARGET, OWNER), inv(missing));
        assert_eq!(register(honest.clone(), attacker, attacker), inv(missing));

        // A copy: the same 32 bytes in an output the attacker controls.
        let TxOut::NameCommit {
            commit_hash: published,
            ..
        } = honest.output
        else {
            unreachable!()
        };
        let copy = Utxo {
            output: TxOut::NameCommit {
                value: 1,
                commitment: attacker,
                commit_hash: published,
            },
            height: 8,
            reward: false,
        };
        // It registers nothing: not the victim's registration (which is
        // what the registrant wanted, paid for by the copier), not one with
        // the attacker's target, not one with the attacker as owner.
        assert_eq!(register(copy.clone(), OWNER, TARGET), inv(missing));
        assert_eq!(register(copy.clone(), OWNER, attacker), inv(missing));
        assert_eq!(register(copy.clone(), attacker, attacker), inv(missing));
        assert_eq!(register(copy, attacker, TARGET), inv(missing));
        // The same bytes in an output under the registrant's committer are
        // an output only the registrant can spend, and it registers exactly
        // the committed registration.
        let gift = Utxo {
            output: TxOut::NameCommit {
                value: 9,
                commitment: COMMITTER,
                commit_hash: published,
            },
            height: 8,
            reward: false,
        };
        assert!(register(gift.clone(), OWNER, TARGET).is_ok());
        assert_eq!(register(gift, OWNER, attacker), inv(missing));

        // A commitment made with the rule before the fix (three parts)
        // registers nothing, whatever the target.
        let old_rule = Utxo {
            output: TxOut::NameCommit {
                value: 1,
                commitment: COMMITTER,
                commit_hash: tagged_parts(domains::QID_COMMIT, &[b"alice", &SALT, &OWNER]),
            },
            height: 8,
            reward: false,
        };
        assert_eq!(register(old_rule.clone(), OWNER, TARGET), inv(missing));
        assert_eq!(register(old_rule, OWNER, OWNER), inv(missing));

        // Owner, target and committer may also all be one commitment.
        let one = Utxo {
            output: TxOut::NameCommit {
                value: 1,
                commitment: OWNER,
                commit_hash: registration_commit_hash(b"alice", &SALT, &OWNER, &OWNER, &OWNER),
            },
            height: 8,
            reward: false,
        };
        assert!(register(one.clone(), OWNER, OWNER).is_ok());
        assert_eq!(register(one, OWNER, TARGET), inv(missing));
    }

    #[test]
    fn register_against_existing_records() {
        let mut records = BTreeMap::new();
        let old = NameRecord {
            outpoint: op(9),
            expiry: 70,
            registered: 10,
        };
        records.insert(b"alice".to_vec(), old);
        let reg = |height: u64| {
            run(
                height,
                vec![(op(1), commit_utxo(b"alice", &OWNER, height - 2))],
                vec![name_out(REG, b"alice")],
                &records,
            )
        };
        // Active, then in grace: live, so it cannot be registered again.
        assert_eq!(reg(11), inv("name is already registered"));
        assert_eq!(reg(70), inv("name is already registered"));
        assert_eq!(reg(71), inv("name is already registered"));
        assert_eq!(reg(90), inv("name is already registered"));
        // After the grace period anyone can register it; the old record is replaced.
        assert_eq!(
            reg(91),
            Ok(Some(NameChange {
                name: b"alice".to_vec(),
                old: Some(old),
                new: NameRecord {
                    outpoint: OutPoint {
                        txid: TXID,
                        index: 0
                    },
                    expiry: 151,
                    registered: 91
                }
            }))
        );
        // A registration may not spend a live record (of any name).
        records.insert(
            b"bob".to_vec(),
            NameRecord {
                outpoint: op(4),
                expiry: 200,
                registered: 1,
            },
        );
        assert_eq!(
            run(
                100,
                vec![
                    (op(1), commit_utxo(b"alice", &OWNER, 98)),
                    (op(4), name_utxo(b"bob", 1))
                ],
                vec![name_out(REG, b"alice")],
                &records
            ),
            inv("registration spends a live name record")
        );
    }

    #[test]
    fn update_and_renew() {
        let mut records = BTreeMap::new();
        let rec = NameRecord {
            outpoint: op(9),
            expiry: 70,
            registered: 10,
        };
        records.insert(b"alice".to_vec(), rec);
        let spend = |height: u64, o: NameOp| {
            run(
                height,
                vec![(op(1), pay_utxo()), (op(9), name_utxo(b"alice", 10))],
                vec![name_out(o, b"alice")],
                &records,
            )
        };
        let changed = |expiry: u64| {
            Ok(Some(NameChange {
                name: b"alice".to_vec(),
                old: Some(rec),
                new: NameRecord {
                    outpoint: OutPoint {
                        txid: TXID,
                        index: 0,
                    },
                    expiry,
                    registered: 10,
                },
            }))
        };
        // UPDATE keeps expiry and registration height; allowed while active.
        assert_eq!(spend(11, NameOp::Update), changed(70));
        assert_eq!(spend(70, NameOp::Update), changed(70));
        // In grace: update rejected, renew accepted.
        assert_eq!(spend(71, NameOp::Update), inv("name update after expiry"));
        assert_eq!(spend(90, NameOp::Update), inv("name update after expiry"));
        assert_eq!(spend(71, NameOp::Renew), changed(131));
        assert_eq!(spend(90, NameOp::Renew), changed(150));
        // RENEW while active: new expiry = expiry + PERIOD, at most 2 * PERIOD ahead.
        assert_eq!(spend(10, NameOp::Renew), changed(130));
        assert_eq!(spend(69, NameOp::Renew), changed(130));
        // After grace the record is not live: the output is an ordinary coin
        // and neither operation has a record to act on.
        assert_eq!(
            spend(91, NameOp::Update),
            inv("name update without spending the name's record")
        );
        assert_eq!(
            spend(91, NameOp::Renew),
            inv("name renewal without spending the name's record")
        );
        assert_eq!(
            run(
                91,
                vec![(op(9), name_utxo(b"alice", 10))],
                vec![TxOut::Pay {
                    value: 1,
                    commitment: [3; 32]
                }],
                &records
            ),
            Ok(None)
        );
        // While live, spending it without a NAME output is invalid.
        for h in [11, 70, 71, 90] {
            assert_eq!(
                run(
                    h,
                    vec![(op(9), name_utxo(b"alice", 10))],
                    vec![TxOut::Pay {
                        value: 1,
                        commitment: [3; 32]
                    }],
                    &records
                ),
                inv("live name record spent without a NAME output for it"),
                "height {h}"
            );
        }
        // Renewal cap: a record already renewed to expiry 130 at height 10
        // cannot be renewed again before height 70.
        let mut renewed = BTreeMap::new();
        renewed.insert(
            b"alice".to_vec(),
            NameRecord {
                outpoint: op(9),
                expiry: 130,
                registered: 10,
            },
        );
        let again = |height: u64| {
            run(
                height,
                vec![(op(9), name_utxo(b"alice", 10))],
                vec![name_out(NameOp::Renew, b"alice")],
                &renewed,
            )
        };
        assert_eq!(again(11), inv("name renewal beyond the cap"));
        assert_eq!(again(69), inv("name renewal beyond the cap"));
        assert_eq!(again(70).unwrap().unwrap().new.expiry, 190);
        assert_eq!(again(130).unwrap().unwrap().new.expiry, 190);
        assert_eq!(again(150).unwrap().unwrap().new.expiry, 210);
    }

    #[test]
    fn records_and_outputs_must_match() {
        let mut records = BTreeMap::new();
        records.insert(
            b"alice".to_vec(),
            NameRecord {
                outpoint: op(9),
                expiry: 70,
                registered: 10,
            },
        );
        records.insert(
            b"bob".to_vec(),
            NameRecord {
                outpoint: op(8),
                expiry: 70,
                registered: 10,
            },
        );
        // UPDATE or RENEW without spending anything of the name.
        for (o, m) in [
            (
                NameOp::Update,
                "name update without spending the name's record",
            ),
            (
                NameOp::Renew,
                "name renewal without spending the name's record",
            ),
        ] {
            assert_eq!(
                run(
                    20,
                    vec![(op(1), pay_utxo())],
                    vec![name_out(o, b"alice")],
                    &records
                ),
                inv(m)
            );
            // Spending another name's record.
            assert_eq!(
                run(
                    20,
                    vec![(op(8), name_utxo(b"bob", 10))],
                    vec![name_out(o, b"alice")],
                    &records
                ),
                inv(m)
            );
            // Spending an old output of the name that is no longer the record's outpoint.
            assert_eq!(
                run(
                    20,
                    vec![(op(7), name_utxo(b"alice", 10))],
                    vec![name_out(o, b"alice")],
                    &records
                ),
                inv(m)
            );
            // A name that has no record at all.
            assert_eq!(
                run(
                    20,
                    vec![(op(7), name_utxo(b"carol", 10))],
                    vec![name_out(o, b"carol")],
                    &records
                ),
                inv(m)
            );
        }
        // An old NAME output that is no longer the record's outpoint spends freely.
        assert_eq!(
            run(
                20,
                vec![(op(7), name_utxo(b"alice", 10))],
                vec![TxOut::Pay {
                    value: 1,
                    commitment: [3; 32]
                }],
                &records
            ),
            Ok(None)
        );
        // Two live records in one transaction.
        assert_eq!(
            run(
                20,
                vec![
                    (op(9), name_utxo(b"alice", 10)),
                    (op(8), name_utxo(b"bob", 10))
                ],
                vec![name_out(NameOp::Update, b"alice")],
                &records
            ),
            inv("transaction spends more than one live name record")
        );
        // Two NAME outputs in one transaction.
        assert_eq!(
            run(
                20,
                vec![(op(9), name_utxo(b"alice", 10))],
                vec![
                    name_out(NameOp::Update, b"alice"),
                    name_out(NameOp::Update, b"alice")
                ],
                &records
            ),
            inv("more than one NAME output")
        );
        assert_eq!(
            run(
                20,
                vec![
                    (op(9), name_utxo(b"alice", 10)),
                    (op(2), commit_utxo(b"carol", &OWNER, 10))
                ],
                vec![name_out(NameOp::Update, b"alice"), name_out(REG, b"carol")],
                &records
            ),
            inv("more than one NAME output")
        );
        // A transaction without names and without name inputs.
        assert_eq!(
            run(
                20,
                vec![(op(1), pay_utxo())],
                vec![TxOut::Data { payload: vec![] }],
                &records
            ),
            Ok(None)
        );
        // A NAME_COMMIT output is an ordinary coin when not used to register.
        assert_eq!(
            run(
                20,
                vec![(op(1), commit_utxo(b"alice", &OWNER, 10))],
                vec![TxOut::Pay {
                    value: 1,
                    commitment: [3; 32]
                }],
                &records
            ),
            Ok(None)
        );
    }

    #[test]
    fn storage_errors_pass_through() {
        let p = Network::Devnet.params();
        let tx = Transaction {
            version: TX_VERSION,
            inputs: vec![op(9)],
            outputs: vec![name_out(NameOp::Update, b"alice")],
            witnesses: vec![],
        };
        let spent = vec![name_utxo(b"alice", 10)];
        let r = check_name_ops(&p, 20, &TXID, &tx, &spent, &mut |_| {
            Err(CoreError::Storage("disk".into()))
        });
        assert_eq!(r, Err(CoreError::Storage("disk".into())));
        let tx = Transaction {
            version: TX_VERSION,
            inputs: vec![op(1)],
            outputs: vec![name_out(REG, b"alice")],
            witnesses: vec![],
        };
        let spent = vec![commit_utxo(b"alice", &OWNER, 18)];
        let r = check_name_ops(&p, 20, &TXID, &tx, &spent, &mut |_| {
            Err(CoreError::Storage("disk".into()))
        });
        assert_eq!(r, Err(CoreError::Storage("disk".into())));
        // Mismatched arguments are an error, not a panic.
        assert!(check_name_ops(&p, 20, &TXID, &tx, &[], &mut |_| Ok(None)).is_err());
    }
}
