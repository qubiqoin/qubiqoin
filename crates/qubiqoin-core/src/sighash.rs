//! Signature hash (specification section 6).
//!
//! ```text
//! P =  DOMAIN
//!   || sighash_flag u8
//!   || version u16
//!   || if not ACP:      H("Qubiqoin/sighash/prevouts/v1", TxIn[0] || .. || TxIn[n_in-1])
//!                    || H("Qubiqoin/sighash/spent/v1",    spent[0] || .. || spent[n_in-1])
//!   || if base = ALL:    H("Qubiqoin/sighash/outputs/v1", u16(n_out) || TxOut[0] || .. || TxOut[n_out-1])
//!   || if base = SINGLE: H("Qubiqoin/sighash/output/v1",  TxOut[i])
//!   || if ACP:           TxIn[i] || H("Qubiqoin/sighash/spent1/v1", spent[i])
//!      else:             u32(i)
//!   || commitment of the spent output [32]
//!   || branch u8
//!
//! M = H("Qubiqoin/sighash/v1", P)
//! A = HP("Qubiqoin/auth/v1", M, key_id)
//! ```
//!
//! [`SighashCache`] computes the three hashes that cover the whole
//! transaction at most once, so signing or validating a transaction with many
//! inputs costs time linear in its size, not quadratic.

use crate::codec::Writer;
use crate::tx::{Transaction, TxOut};
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::{tagged, tagged_parts};
use std::sync::OnceLock;

/// ALL: commits to all inputs and all outputs.
pub const SIGHASH_ALL: u8 = 0x01;
/// NONE: commits to all inputs, no outputs.
pub const SIGHASH_NONE: u8 = 0x02;
/// SINGLE: commits to all inputs and the output with the same index.
pub const SIGHASH_SINGLE: u8 = 0x03;
/// ANYONECANPAY bit: commits to this input only.
pub const SIGHASH_ANYONECANPAY: u8 = 0x80;

/// Which outputs a signature commits to (the low 7 bits of the flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SighashBase {
    All,
    None,
    Single,
}

/// One of the six defined signature hash flags (section 6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SighashFlag {
    All,
    None,
    Single,
    AllAnyoneCanPay,
    NoneAnyoneCanPay,
    SingleAnyoneCanPay,
}

impl SighashFlag {
    pub const EVERY: [SighashFlag; 6] = [
        Self::All,
        Self::None,
        Self::Single,
        Self::AllAnyoneCanPay,
        Self::NoneAnyoneCanPay,
        Self::SingleAnyoneCanPay,
    ];

    /// The flag with this wire value; `None` for every undefined value.
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0x01 => Some(Self::All),
            0x02 => Some(Self::None),
            0x03 => Some(Self::Single),
            0x81 => Some(Self::AllAnyoneCanPay),
            0x82 => Some(Self::NoneAnyoneCanPay),
            0x83 => Some(Self::SingleAnyoneCanPay),
            _ => None,
        }
    }
    pub fn to_u8(self) -> u8 {
        match self {
            Self::All => 0x01,
            Self::None => 0x02,
            Self::Single => 0x03,
            Self::AllAnyoneCanPay => 0x81,
            Self::NoneAnyoneCanPay => 0x82,
            Self::SingleAnyoneCanPay => 0x83,
        }
    }
    pub fn base(self) -> SighashBase {
        match self {
            Self::All | Self::AllAnyoneCanPay => SighashBase::All,
            Self::None | Self::NoneAnyoneCanPay => SighashBase::None,
            Self::Single | Self::SingleAnyoneCanPay => SighashBase::Single,
        }
    }
    pub fn anyone_can_pay(self) -> bool {
        matches!(
            self,
            Self::AllAnyoneCanPay | Self::NoneAnyoneCanPay | Self::SingleAnyoneCanPay
        )
    }
}

/// `DOMAIN = HP("Qubiqoin/domain/v1", chain_id, genesis_hash)` (section 2).
pub fn domain(chain_id: &str, genesis_hash: &Hash32) -> Hash32 {
    tagged_parts(
        domains::NETWORK_DOMAIN,
        &[chain_id.as_bytes(), genesis_hash],
    )
}

/// `A = HP("Qubiqoin/auth/v1", M, key_id)`: the message both components of
/// one participant sign (section 6.3).
pub fn auth_message(m: &Hash32, key_id: &Hash32) -> Hash32 {
    tagged_parts(domains::AUTH, &[m, key_id])
}

/// Signature hashes of one transaction, with the sub-hashes shared by all
/// inputs computed at most once.
pub struct SighashCache<'a> {
    domain: Hash32,
    tx: &'a Transaction,
    /// The output each input spends, in input order.
    spent: &'a [TxOut],
    prevouts: OnceLock<Hash32>,
    spent_all: OnceLock<Hash32>,
    outputs: OnceLock<Hash32>,
}

impl<'a> SighashCache<'a> {
    /// `spent[j]` is the output input `j` spends (a reward output is a PAY
    /// output). Fails unless there is exactly one per input.
    pub fn new(domain: Hash32, tx: &'a Transaction, spent: &'a [TxOut]) -> Result<Self> {
        if spent.len() != tx.inputs.len() {
            return Err(CoreError::Invalid(
                "sighash needs the spent output of every input",
            ));
        }
        Ok(Self {
            domain,
            tx,
            spent,
            prevouts: OnceLock::new(),
            spent_all: OnceLock::new(),
            outputs: OnceLock::new(),
        })
    }

    fn prevouts_hash(&self) -> Hash32 {
        *self.prevouts.get_or_init(|| {
            let mut w = Writer::with_capacity(36 * self.tx.inputs.len());
            for i in &self.tx.inputs {
                i.encode(&mut w);
            }
            tagged(domains::SIGHASH_PREVOUTS, &w.0)
        })
    }

    fn spent_hash(&self) -> Hash32 {
        *self.spent_all.get_or_init(|| {
            let mut w = Writer::default();
            for o in self.spent {
                o.encode(&mut w);
            }
            tagged(domains::SIGHASH_SPENT, &w.0)
        })
    }

    fn outputs_hash(&self) -> Hash32 {
        *self.outputs.get_or_init(|| {
            let mut w = Writer::default();
            w.u16(self.tx.outputs.len() as u16);
            for o in &self.tx.outputs {
                o.encode(&mut w);
            }
            tagged(domains::SIGHASH_OUTPUTS, &w.0)
        })
    }

    /// The preimage `P` of the signature hash of input `input` under `flag`
    /// for the selected `branch`.
    pub fn preimage(&self, input: usize, flag: SighashFlag, branch: u8) -> Result<Vec<u8>> {
        let (Some(txin), Some(spent)) = (self.tx.inputs.get(input), self.spent.get(input)) else {
            return Err(CoreError::Invalid("sighash input index out of range"));
        };
        let Some(commitment) = spent.commitment() else {
            return Err(CoreError::Invalid("input spends an unspendable output"));
        };
        let index = u32::try_from(input)
            .map_err(|_| CoreError::Invalid("sighash input index out of range"))?;
        let mut w = Writer::with_capacity(240);
        w.raw(&self.domain).u8(flag.to_u8()).u16(self.tx.version);
        if !flag.anyone_can_pay() {
            w.raw(&self.prevouts_hash()).raw(&self.spent_hash());
        }
        match flag.base() {
            SighashBase::All => {
                w.raw(&self.outputs_hash());
            }
            SighashBase::Single => {
                let Some(out) = self.tx.outputs.get(input) else {
                    return Err(CoreError::Invalid("SINGLE without a matching output"));
                };
                w.raw(&tagged(domains::SIGHASH_OUTPUT, &out.to_bytes()));
            }
            SighashBase::None => {}
        }
        if flag.anyone_can_pay() {
            txin.encode(&mut w);
            w.raw(&tagged(domains::SIGHASH_SPENT1, &spent.to_bytes()));
        } else {
            w.u32(index);
        }
        w.raw(commitment).u8(branch);
        Ok(w.0)
    }

    /// `M = H("Qubiqoin/sighash/v1", P)`.
    pub fn message(&self, input: usize, flag: SighashFlag, branch: u8) -> Result<Hash32> {
        Ok(tagged(
            domains::SIGHASH,
            &self.preimage(input, flag, branch)?,
        ))
    }

    /// `A` for one participant: [`SighashCache::message`] bound to `key_id`.
    pub fn auth_message(
        &self,
        input: usize,
        flag: SighashFlag,
        branch: u8,
        key_id: &Hash32,
    ) -> Result<Hash32> {
        Ok(auth_message(&self.message(input, flag, branch)?, key_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::{NameOp, OutPoint, TX_VERSION, Witness};

    fn tx_and_spent() -> (Transaction, Vec<TxOut>) {
        let inputs: Vec<OutPoint> = (0..3u8)
            .map(|i| OutPoint {
                txid: [0x10 + i; 32],
                index: 7 + i as u32,
            })
            .collect();
        let outputs = vec![
            TxOut::Pay {
                value: 1_000,
                commitment: [0x21; 32],
            },
            TxOut::Data {
                payload: b"hello".to_vec(),
            },
        ];
        let spent = vec![
            TxOut::Pay {
                value: 500,
                commitment: [0x31; 32],
            },
            TxOut::NameCommit {
                value: 600,
                commitment: [0x32; 32],
                commit_hash: [0x42; 32],
            },
            TxOut::Name {
                value: 700,
                commitment: [0x33; 32],
                op: NameOp::Update,
                name: b"alice".to_vec(),
                target: [0x43; 32],
            },
        ];
        let tx = Transaction {
            version: TX_VERSION,
            inputs,
            outputs,
            witnesses: vec![],
        };
        (tx, spent)
    }

    const DOMAIN: Hash32 = [0xd0; 32];

    /// `P` built by hand from the specification text, independently of the
    /// cache.
    fn spec_preimage(tx: &Transaction, spent: &[TxOut], i: usize, flag: u8, branch: u8) -> Vec<u8> {
        let acp = flag & 0x80 != 0;
        let base = flag & 0x7f;
        let mut p = DOMAIN.to_vec();
        p.push(flag);
        p.extend_from_slice(&tx.version.to_le_bytes());
        if !acp {
            let mut all_in = Vec::new();
            for inp in &tx.inputs {
                all_in.extend_from_slice(&inp.txid);
                all_in.extend_from_slice(&inp.index.to_le_bytes());
            }
            p.extend_from_slice(&tagged("Qubiqoin/sighash/prevouts/v1", &all_in));
            let mut all_spent = Vec::new();
            for s in spent {
                all_spent.extend_from_slice(&s.to_bytes());
            }
            p.extend_from_slice(&tagged("Qubiqoin/sighash/spent/v1", &all_spent));
        }
        if base == 1 {
            let mut outs = (tx.outputs.len() as u16).to_le_bytes().to_vec();
            for o in &tx.outputs {
                outs.extend_from_slice(&o.to_bytes());
            }
            p.extend_from_slice(&tagged("Qubiqoin/sighash/outputs/v1", &outs));
        }
        if base == 3 {
            p.extend_from_slice(&tagged(
                "Qubiqoin/sighash/output/v1",
                &tx.outputs[i].to_bytes(),
            ));
        }
        if acp {
            p.extend_from_slice(&tx.inputs[i].txid);
            p.extend_from_slice(&tx.inputs[i].index.to_le_bytes());
            p.extend_from_slice(&tagged("Qubiqoin/sighash/spent1/v1", &spent[i].to_bytes()));
        } else {
            p.extend_from_slice(&(i as u32).to_le_bytes());
        }
        p.extend_from_slice(spent[i].commitment().unwrap());
        p.push(branch);
        p
    }

    #[test]
    fn flags() {
        for v in 0u8..=255 {
            let defined = matches!(v, 0x01 | 0x02 | 0x03 | 0x81 | 0x82 | 0x83);
            assert_eq!(SighashFlag::from_u8(v).is_some(), defined, "{v:#04x}");
            if let Some(f) = SighashFlag::from_u8(v) {
                assert_eq!(f.to_u8(), v);
                assert_eq!(f.anyone_can_pay(), v & 0x80 != 0);
                assert_eq!(
                    f.base(),
                    match v & 0x7f {
                        1 => SighashBase::All,
                        2 => SighashBase::None,
                        _ => SighashBase::Single,
                    }
                );
            }
        }
        assert_eq!(SighashFlag::EVERY.len(), 6);
        assert_eq!(SIGHASH_ALL | SIGHASH_ANYONECANPAY, 0x81);
        assert_eq!(SIGHASH_NONE | SIGHASH_ANYONECANPAY, 0x82);
        assert_eq!(SIGHASH_SINGLE | SIGHASH_ANYONECANPAY, 0x83);
    }

    #[test]
    fn preimage_matches_the_specification_for_every_flag_and_input() {
        let (tx, spent) = tx_and_spent();
        let cache = SighashCache::new(DOMAIN, &tx, &spent).unwrap();
        for flag in SighashFlag::EVERY {
            for i in 0..tx.inputs.len() {
                for branch in [0u8, 1, 7] {
                    let got = cache.preimage(i, flag, branch);
                    if flag.base() == SighashBase::Single && i >= tx.outputs.len() {
                        assert_eq!(
                            got,
                            Err(CoreError::Invalid("SINGLE without a matching output"))
                        );
                        assert!(cache.message(i, flag, branch).is_err());
                        continue;
                    }
                    let want = spec_preimage(&tx, &spent, i, flag.to_u8(), branch);
                    assert_eq!(got.unwrap(), want, "{flag:?} input {i}");
                    let m = tagged("Qubiqoin/sighash/v1", &want);
                    assert_eq!(cache.message(i, flag, branch).unwrap(), m);
                    let key_id = [0x77; 32];
                    assert_eq!(
                        cache.auth_message(i, flag, branch, &key_id).unwrap(),
                        tagged_parts("Qubiqoin/auth/v1", &[&m, &key_id])
                    );
                }
            }
        }
        // Lengths of P: DOMAIN 32 + flag 1 + version 2 + ... + commitment 32 + branch 1.
        let len = |f, i| cache.preimage(i, f, 0).unwrap().len();
        assert_eq!(len(SighashFlag::All, 0), 35 + 64 + 32 + 4 + 33);
        assert_eq!(len(SighashFlag::None, 0), 35 + 64 + 4 + 33);
        assert_eq!(len(SighashFlag::Single, 0), 35 + 64 + 32 + 4 + 33);
        assert_eq!(len(SighashFlag::AllAnyoneCanPay, 0), 35 + 32 + 36 + 32 + 33);
        assert_eq!(len(SighashFlag::NoneAnyoneCanPay, 0), 35 + 36 + 32 + 33);
        assert_eq!(
            len(SighashFlag::SingleAnyoneCanPay, 0),
            35 + 32 + 36 + 32 + 33
        );
    }

    /// What each flag commits to: changing a part changes `M` exactly when
    /// the flag covers that part.
    #[test]
    fn coverage_of_each_flag() {
        let (tx, spent) = tx_and_spent();
        let m = |tx: &Transaction, spent: &[TxOut], i: usize, f: SighashFlag| {
            SighashCache::new(DOMAIN, tx, spent)
                .unwrap()
                .message(i, f, 0)
                .unwrap()
        };
        for flag in SighashFlag::EVERY {
            let acp = flag.anyone_can_pay();
            let base = m(&tx, &spent, 0, flag);

            // Another input's outpoint.
            let mut t = tx.clone();
            t.inputs[2].index += 1;
            assert_eq!(m(&t, &spent, 0, flag) != base, !acp, "{flag:?} other input");
            // An added input.
            let mut t = tx.clone();
            t.inputs.push(OutPoint {
                txid: [0x99; 32],
                index: 0,
            });
            let mut s = spent.clone();
            s.push(spent[0].clone());
            assert_eq!(m(&t, &s, 0, flag) != base, !acp, "{flag:?} added input");
            // Another input's spent output (its value).
            let mut s = spent.clone();
            s[1] = TxOut::NameCommit {
                value: 601,
                commitment: [0x32; 32],
                commit_hash: [0x42; 32],
            };
            assert_eq!(m(&tx, &s, 0, flag) != base, !acp, "{flag:?} other spent");
            // This input's outpoint and spent output: always covered.
            let mut t = tx.clone();
            t.inputs[0].index += 1;
            assert_ne!(m(&t, &spent, 0, flag), base, "{flag:?} own input");
            let mut s = spent.clone();
            s[0] = TxOut::Pay {
                value: 501,
                commitment: [0x31; 32],
            };
            assert_ne!(m(&tx, &s, 0, flag), base, "{flag:?} own spent value");
            let mut s = spent.clone();
            s[0] = TxOut::Pay {
                value: 500,
                commitment: [0x39; 32],
            };
            assert_ne!(m(&tx, &s, 0, flag), base, "{flag:?} own commitment");

            // The output with the same index.
            let mut t = tx.clone();
            t.outputs[0] = TxOut::Pay {
                value: 999,
                commitment: [0x21; 32],
            };
            assert_eq!(
                m(&t, &spent, 0, flag) != base,
                flag.base() != SighashBase::None,
                "{flag:?} own output"
            );
            // Another output.
            let mut t = tx.clone();
            t.outputs[1] = TxOut::Data {
                payload: b"hullo".to_vec(),
            };
            assert_eq!(
                m(&t, &spent, 0, flag) != base,
                flag.base() == SighashBase::All,
                "{flag:?} other output"
            );
            // An added output.
            let mut t = tx.clone();
            t.outputs.push(TxOut::Data { payload: vec![] });
            assert_eq!(
                m(&t, &spent, 0, flag) != base,
                flag.base() == SighashBase::All,
                "{flag:?} added output"
            );

            // The witnesses are never covered.
            let mut t = tx.clone();
            t.witnesses.push(Witness {
                policy: vec![1, 2, 3],
                branch: 0,
                preimage: Some([5; 32]),
                auths: vec![],
            });
            assert_eq!(m(&t, &spent, 0, flag), base);

            // Flag, branch, domain, version and input index are always covered.
            let c = SighashCache::new(DOMAIN, &tx, &spent).unwrap();
            assert_ne!(c.message(0, flag, 1).unwrap(), base);
            let other = SighashCache::new([0xd1; 32], &tx, &spent).unwrap();
            assert_ne!(other.message(0, flag, 0).unwrap(), base);
            let mut t = tx.clone();
            t.version = 2;
            assert_ne!(m(&t, &spent, 0, flag), base);
            for other in SighashFlag::EVERY {
                if other != flag {
                    assert_ne!(m(&tx, &spent, 0, other), base, "{flag:?} vs {other:?}");
                }
            }
        }
        // Two inputs spending identical outputs still sign different messages.
        let s = vec![spent[0].clone(), spent[0].clone(), spent[0].clone()];
        for flag in [
            SighashFlag::All,
            SighashFlag::None,
            SighashFlag::NoneAnyoneCanPay,
        ] {
            assert_ne!(m(&tx, &s, 0, flag), m(&tx, &s, 1, flag), "{flag:?}");
        }
    }

    #[test]
    fn errors() {
        let (tx, spent) = tx_and_spent();
        assert!(SighashCache::new(DOMAIN, &tx, &spent[..2]).is_err());
        let cache = SighashCache::new(DOMAIN, &tx, &spent).unwrap();
        assert_eq!(
            cache.message(3, SighashFlag::All, 0),
            Err(CoreError::Invalid("sighash input index out of range"))
        );
        // SINGLE: inputs 0 and 1 have an output with the same index, input 2 has none.
        assert!(cache.message(1, SighashFlag::Single, 0).is_ok());
        assert!(cache.message(2, SighashFlag::Single, 0).is_err());
        assert!(
            cache
                .message(2, SighashFlag::SingleAnyoneCanPay, 0)
                .is_err()
        );
        // A DATA output has no commitment and can never be the spent output.
        let mut s = spent.clone();
        s[0] = TxOut::Data { payload: vec![] };
        let cache = SighashCache::new(DOMAIN, &tx, &s).unwrap();
        assert_eq!(
            cache.message(0, SighashFlag::All, 0),
            Err(CoreError::Invalid("input spends an unspendable output"))
        );
    }

    #[test]
    fn domain_and_auth_message() {
        let g = [0x05; 32];
        assert_eq!(
            domain("qubiqoin-devnet-1", &g),
            tagged_parts("Qubiqoin/domain/v1", &[b"qubiqoin-devnet-1", &g])
        );
        assert_ne!(
            domain("qubiqoin-devnet-1", &g),
            domain("qubiqoin-testnet-1", &g)
        );
        assert_ne!(
            domain("qubiqoin-devnet-1", &g),
            domain("qubiqoin-devnet-1", &[6; 32])
        );
        assert_ne!(
            auth_message(&[1; 32], &[2; 32]),
            auth_message(&[2; 32], &[1; 32])
        );
    }
}
