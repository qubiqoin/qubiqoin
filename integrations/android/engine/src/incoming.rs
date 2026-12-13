//! Untrusted incoming payment hints. Only the verified block scan ever
//! changes wallet history, spendable coins or the status of a payment.

use crate::{Lease, Result, payments::endpoint};
use qubiqoin_client::{ChainTip, ClientOptions, MempoolSummary, NodeClient, amount::format_qbq};
use qubiqoin_core::{
    Hash32, Network,
    address::Address,
    emission::MAX_SUPPLY,
    tx::{OutPoint, Transaction, TxOut},
};
use qubiqoin_wallet_core::{Purpose, Wallet, state::Owner};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

const UNAVAILABLE: &str = "Incoming payment check unavailable. Sync to check confirmed payments.";
const MAX_POOL: usize = 500;
const MAX_ITEMS: usize = qubiqoin_client::express::MAX_RECIPIENTS + 1;
const MAX_FETCH: usize = 8;
const FETCH_TIME: Duration = Duration::from_secs(2);
const HINT_LIFETIME: Duration = Duration::from_secs(45);

struct Entry {
    inputs: Vec<OutPoint>,
    outputs: Vec<(u32, Hash32, u64)>,
}

impl Entry {
    fn decode(id: &Hash32, bytes: &[u8]) -> Option<Self> {
        // from_bytes checks the context-free transaction bounds. The txid
        // commits to these outputs, but cannot prove the payment is valid.
        let tx = Transaction::from_bytes(bytes).ok()?;
        if tx.txid() != *id || tx.outputs.len() > MAX_ITEMS || tx.inputs.len() > MAX_ITEMS {
            return None;
        }
        let outputs = tx
            .outputs
            .into_iter()
            .enumerate()
            .filter_map(|(index, output)| match output {
                TxOut::Pay { commitment, value } => Some((index as u32, commitment, value)),
                _ => None,
            })
            .collect();
        Some(Self {
            inputs: tx.inputs,
            outputs,
        })
    }
}

/// Short-lived public data only. No keys, address lists or wallet identifiers
/// are used for network requests. Dropping the session also clears this pool.
#[derive(Default)]
pub(super) struct Pool {
    client: Option<NodeClient>,
    seen: BTreeMap<Hash32, Entry>,
    missing: VecDeque<Hash32>,
    advertised: Option<ChainTip>,
    checked: Option<Instant>,
    complete: bool,
}

#[derive(Default)]
pub(super) struct Matches {
    pub rows: Vec<Value>,
    pub total: u64,
    pub complete: bool,
}

impl Pool {
    pub fn client(&self) -> Option<&NodeClient> {
        self.client.as_ref()
    }

    pub fn retain_node(&mut self, url: &str) {
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.url() != url.trim_end_matches('/'))
        {
            *self = Self::default();
        }
    }

    pub fn watch(&mut self, network: Network, node: &str, lease: Lease<'_>) -> Result<()> {
        let url = endpoint(network, node)?;
        self.retain_node(url);
        if self.client.is_none() {
            let options = ClientOptions {
                connect_timeout: FETCH_TIME,
                timeout: Duration::from_secs(3),
                ..ClientOptions::default()
            };
            self.client = Some(NodeClient::with_options(url, &options).map_err(|_| UNAVAILABLE)?);
        }
        let client = self.client.clone().ok_or(UNAVAILABLE)?;
        let info = client.info().map_err(|_| UNAVAILABLE)?;
        let params = network.params();
        if info.network != network
            || info.genesis != params.genesis_hash()
            || info.chain_id != params.chain_id
            || (network == Network::Mainnet && !info.synced)
        {
            return Err(UNAVAILABLE.into());
        }
        lease.check()?;
        let pool = client.mempool().map_err(|_| UNAVAILABLE)?;
        self.advertised = Some(ChainTip {
            height: info.height,
            hash: info.tip,
        });
        self.scan(pool, |id| {
            lease.check()?;
            Ok(client.raw_tx(id).ok().flatten())
        })?;
        lease.check()
    }

    fn scan(
        &mut self,
        pool: MempoolSummary,
        mut raw: impl FnMut(&Hash32) -> Result<Option<Vec<u8>>>,
    ) -> Result<()> {
        let ids: BTreeSet<_> = pool.txs.iter().take(MAX_POOL).map(|tx| tx.txid).collect();
        self.seen.retain(|id, _| ids.contains(id));
        self.missing.retain(|id| ids.contains(id));
        let queued: BTreeSet<_> = self.missing.iter().copied().collect();
        // New arrivals get priority over an existing backlog. An unavailable
        // body rejoins the back of the queue so it cannot block later ones.
        for id in &ids {
            if !self.seen.contains_key(id) && !queued.contains(id) {
                self.missing.push_front(*id);
            }
        }
        let start = Instant::now();
        for _ in 0..self.missing.len().min(MAX_FETCH) {
            if start.elapsed() >= FETCH_TIME {
                break;
            }
            let Some(id) = self.missing.pop_front() else {
                break;
            };
            if let Some(bytes) = raw(&id)?
                && let Some(entry) = Entry::decode(&id, &bytes)
            {
                self.seen.insert(id, entry);
            } else {
                self.missing.push_back(id);
            }
        }
        self.checked = Some(Instant::now());
        self.complete = self.seen.len() == pool.txs.len() && self.seen.len() as u64 == pool.count;
        Ok(())
    }

    pub fn info(&self, wallet: &Wallet) -> Value {
        let local = wallet.state().scan.recent.last().map(|block| ChainTip {
            height: block.height,
            hash: block.hash,
        });
        json!({
            "needsSync": self.advertised != local,
            "lightNode": self.client.as_ref().map(NodeClient::url),
        })
    }

    pub fn matches(&self, wallet: &Wallet) -> Matches {
        if !self.checked.is_some_and(|t| t.elapsed() < HINT_LIFETIME) {
            return Matches::default();
        }
        let mut result = Matches {
            complete: self.complete,
            ..Matches::default()
        };
        if self.seen.is_empty() {
            return result;
        }
        // Deeply spent coins may have left the wallet's UTXO cache. Its
        // retained history still prevents replays of those transactions.
        let known: BTreeSet<_> = wallet
            .state()
            .history
            .iter()
            .map(|entry| entry.txid)
            .chain(wallet.pending().iter().map(|entry| entry.txid))
            .filter(|id| self.seen.contains_key(id))
            .collect();
        let mut spent = BTreeSet::new();
        let mut count = 0;
        for (id, entry) in &self.seen {
            // Skip local sends, including payments back to this wallet.
            if known.contains(id)
                || entry
                    .inputs
                    .iter()
                    .any(|input| wallet.state().outputs.contains_key(input))
            {
                continue;
            }
            let mut outputs = Vec::new();
            let mut amount = 0;
            for &(index, commitment, value) in &entry.outputs {
                if !matches!(wallet.owner_of(&commitment), Some(Owner::Key(key)) if key.purpose == Purpose::Receive)
                    || wallet
                        .state()
                        .outputs
                        .contains_key(&OutPoint { txid: *id, index })
                {
                    continue;
                }
                amount += value;
                outputs.push(json!({
                    "index":index, "address":Address::new(wallet.network(),commitment).encode(),
                    "amount":format_qbq(value),
                }));
            }
            if outputs.is_empty() {
                continue;
            }
            // Conflicting claims, impossible totals or excessive output
            // lists cannot make a larger pending amount appear on screen.
            count += outputs.len();
            if count > MAX_ITEMS
                || amount > MAX_SUPPLY - result.total
                || entry.inputs.iter().any(|input| !spent.insert(input))
            {
                return Matches::default();
            }
            result.total += amount;
            result.rows.push(json!({
                "txid":hex::encode(id), "height":-1, "time":0, "kind":"received",
                "amount":format_qbq(amount), "fee":null, "status":"pending", "outputs":outputs,
            }));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_chain;
    use qubiqoin_client::MempoolTx;
    use qubiqoin_core::tx::{TX_VERSION, Witness};

    fn listing(ids: &[Hash32]) -> MempoolSummary {
        MempoolSummary {
            count: ids.len() as u64,
            bytes: 0,
            txs: ids
                .iter()
                .map(|txid| MempoolTx {
                    txid: *txid,
                    fee: 0,
                    size: 0,
                    fee_per_kb: 0,
                })
                .collect(),
        }
    }

    fn payment(commitment: Hash32, value: u64) -> Transaction {
        Transaction {
            version: TX_VERSION,
            inputs: vec![OutPoint {
                txid: [3; 32],
                index: 10,
            }],
            outputs: vec![
                TxOut::Data { payload: vec![4] },
                TxOut::Pay { commitment, value },
                TxOut::Pay {
                    commitment,
                    value: 50_000,
                },
                TxOut::Pay {
                    commitment: [40; 32],
                    value: 200_000,
                },
            ],
            witnesses: vec![Witness {
                policy: vec![],
                branch: 0,
                preimage: None,
                auths: vec![],
            }],
        }
    }

    #[test]
    fn local_matches_are_deduplicated_and_dropped_on_eviction_or_timeout() {
        let mut wallet = test_chain::wallet_with_gap(101, 1);
        let address = wallet.new_address(None).unwrap();
        let tx = payment(address.commitment, 100_000);
        let bytes = tx.to_bytes();
        let id = tx.txid();
        let mut cache = Pool::default();
        cache
            .scan(listing(&[[11; 32]]), |_| Ok(Some(bytes.clone())))
            .unwrap();
        assert!(cache.seen.is_empty());
        assert!(!cache.matches(&wallet).complete);
        cache
            .scan(listing(&[id]), |_| Ok(Some(vec![1u8; 4])))
            .unwrap();
        assert!(cache.seen.is_empty());
        cache
            .scan(listing(&[id, id]), |_| Ok(Some(bytes.clone())))
            .unwrap();
        let matched = cache.matches(&wallet);
        assert!(!matched.complete);
        assert_eq!(matched.total, 150_000);
        assert_eq!(matched.rows.len(), 1);
        assert_eq!(matched.rows[0]["outputs"][0]["index"], 1);
        assert_eq!(matched.rows[0]["outputs"][1]["index"], 2);
        assert_eq!(matched.rows[0]["outputs"][1]["address"], address.encode());
        cache
            .scan(listing(&[id]), |_| panic!("refetched unchanged body"))
            .unwrap();
        assert!(cache.matches(&wallet).complete);
        cache.checked = Some(Instant::now() - HINT_LIFETIME);
        assert_eq!(cache.matches(&wallet).total, 0);
        cache.scan(listing(&[]), |_| unreachable!()).unwrap();
        assert!(cache.seen.is_empty());
        assert!(cache.missing.is_empty());
        assert!(cache.matches(&wallet).complete);
    }

    #[test]
    fn conflicting_inputs_and_non_receive_keys_do_not_announce_top_ups() {
        let mut wallet = test_chain::wallet_with_gap(100, 1);
        let address = wallet.new_address(None).unwrap();
        let first = payment(address.commitment, 100_000);
        let second = payment(address.commitment, 200_000);
        let mut cache = Pool::default();
        cache
            .scan(listing(&[first.txid(), second.txid()]), |id| {
                Ok(Some(if id == &first.txid() {
                    first.to_bytes()
                } else {
                    second.to_bytes()
                }))
            })
            .unwrap();
        assert!(!cache.matches(&wallet).complete);
        assert_eq!(cache.matches(&wallet).total, 0);
        let mining = payment(wallet.mining_address().unwrap().commitment, 100_000);
        cache
            .scan(listing(&[mining.txid()]), |_| Ok(Some(mining.to_bytes())))
            .unwrap();
        assert!(cache.matches(&wallet).complete);
        assert!(cache.matches(&wallet).rows.is_empty());
    }

    #[test]
    fn failed_fetches_rotate_and_new_arrivals_get_priority() {
        let mut ids: Vec<_> = (0u8..24).map(|n| [n; 32]).collect();
        let mut cache = Pool::default();
        let mut tried = Vec::new();
        for _ in 0..2 {
            cache
                .scan(listing(&ids), |id| {
                    tried.push(*id);
                    Ok(None)
                })
                .unwrap();
        }
        assert_eq!(tried.len(), 2 * MAX_FETCH);
        assert_eq!(tried.iter().collect::<BTreeSet<_>>().len(), tried.len());
        ids.push([123; 32]);
        tried.clear();
        cache
            .scan(listing(&ids), |id| {
                tried.push(*id);
                Ok(None)
            })
            .unwrap();
        assert_eq!(tried[0], [123; 32]);
        assert_eq!(tried.len(), MAX_FETCH);
        assert!(!cache.complete);
    }
}
