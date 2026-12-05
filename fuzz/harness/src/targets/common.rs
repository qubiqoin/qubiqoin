//! Helpers shared by the targets.

use crate::rng::Rng;
use arbitrary::Unstructured;
use qubiqoin_core::consensus::{StateView, Utxo};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::policy::policy_commitment;
use qubiqoin_core::reward::{Account, RewardView};
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::{ChainParams, Hash32, Network};
use std::sync::OnceLock;

/// Devnet parameters, computed once.
pub fn devnet() -> &'static ChainParams {
    static P: OnceLock<ChainParams> = OnceLock::new();
    P.get_or_init(|| Network::Devnet.params())
}

/// `DOMAIN` of every network, computed once.
pub fn domains() -> &'static [(Network, Hash32); 3] {
    static D: OnceLock<[(Network, Hash32); 3]> = OnceLock::new();
    D.get_or_init(|| Network::ALL.map(|n| (n, n.params().domain())))
}

/// The input as text: valid UTF-8 as it is, anything else lossily.
pub fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(data).into_owned()
}

/// Infallible structured-input reader over `arbitrary::Unstructured`: when
/// the input runs out every request answers zero, false or empty.
pub struct Gen<'a> {
    pub u: Unstructured<'a>,
}

impl<'a> Gen<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            u: Unstructured::new(data),
        }
    }
    pub fn u8(&mut self) -> u8 {
        self.u.arbitrary().unwrap_or(0)
    }
    pub fn u16(&mut self) -> u16 {
        self.u.arbitrary().unwrap_or(0)
    }
    pub fn u32(&mut self) -> u32 {
        self.u.arbitrary().unwrap_or(0)
    }
    pub fn u64(&mut self) -> u64 {
        self.u.arbitrary().unwrap_or(0)
    }
    pub fn u128(&mut self) -> u128 {
        self.u.arbitrary().unwrap_or(0)
    }
    pub fn bool(&mut self) -> bool {
        self.u.arbitrary().unwrap_or(false)
    }
    /// Uniform in `lo..=hi`.
    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        if lo >= hi {
            return lo;
        }
        self.u.int_in_range(lo..=hi).unwrap_or(lo)
    }
    /// True about `n` times in `d`.
    pub fn chance(&mut self, n: u8, d: u8) -> bool {
        self.u.ratio(n, d.max(1)).unwrap_or(false)
    }
    pub fn hash(&mut self) -> Hash32 {
        self.u.arbitrary().unwrap_or([0; 32])
    }
    /// Up to `max` bytes taken from the input.
    pub fn bytes(&mut self, max: usize) -> Vec<u8> {
        let n = self.range(0, max).min(self.u.len());
        self.u.bytes(n).map(<[u8]>::to_vec).unwrap_or_default()
    }
    /// A generator for large filler fields, seeded from the input.
    pub fn rng(&mut self) -> Rng {
        Rng::new(self.u64())
    }
    pub fn is_empty(&self) -> bool {
        self.u.is_empty()
    }
    /// What is left of the input.
    pub fn rest(&mut self) -> Vec<u8> {
        let n = self.u.len();
        self.u.bytes(n).map(<[u8]>::to_vec).unwrap_or_default()
    }
}

/// A chain state without any output, name or share.
pub struct EmptyView;

impl RewardView for EmptyView {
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

impl StateView for EmptyView {
    fn utxo(&self, _outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        Ok(None)
    }
    fn name(&self, _name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        Ok(None)
    }
    fn main_hash(&self, _height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Ok(None)
    }
    fn share_seen(&self, _hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(false)
    }
}

/// A chain state made for one transaction: every input spends a PAY output
/// of `value` whose commitment is the hash of the policy bytes its witness
/// carries. Validation then goes as deep as the transaction allows (policy
/// decoding, branch, conditions, key ids, signatures).
pub struct MatchingView {
    outputs: Vec<(OutPoint, Utxo)>,
}

impl MatchingView {
    pub fn for_tx(tx: &Transaction, value: u64, height: u64) -> Self {
        let outputs = tx
            .inputs
            .iter()
            .zip(&tx.witnesses)
            .map(|(o, w)| {
                (
                    *o,
                    Utxo {
                        output: TxOut::Pay {
                            value,
                            commitment: policy_commitment(&w.policy),
                        },
                        height,
                        reward: false,
                    },
                )
            })
            .collect();
        Self { outputs }
    }
    pub fn spent(&self) -> Vec<TxOut> {
        self.outputs.iter().map(|(_, u)| u.output.clone()).collect()
    }
}

impl RewardView for MatchingView {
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

impl StateView for MatchingView {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        Ok(self
            .outputs
            .iter()
            .find(|(o, _)| o == outpoint)
            .map(|(_, u)| u.clone()))
    }
    fn name(&self, _name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        Ok(None)
    }
    fn main_hash(&self, _height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Ok(None)
    }
    fn share_seen(&self, _hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(false)
    }
}
