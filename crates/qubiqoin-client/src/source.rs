//! [`NodeSource`]: the chain as a wallet may use it, from one or several
//! nodes, verified.
//!
//! See the crate documentation for what is verified and what stays trusted
//! at every level.

use crate::error::{ClientError, Result};
use crate::http::{ClientOptions, NameStatus, NodeClient, NodeInfo, TxInfo, UtxoInfo};
use crate::light_source::{ChainHashes, HttpSource, SourceLink};
use qubiqoin_core::address::Address;
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::filter::filter_hash;
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::{Payout, payout_digest};
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{ChainParams, Hash32, Network};
use qubiqoin_light::client::{SourceOutcome, SyncOptions};
use qubiqoin_light::source::MAX_FILTERS_PER_REQUEST;
use qubiqoin_light::{LightClient, LightError, NameLevel, ResolveMode};
use qubiqoin_wallet_core::chain::{PrivacyReducing, SourceResult};
use qubiqoin_wallet_core::{ChainSource, ChainTip, FeeEstimate, NameEvent, NameInfo};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::mpsc;

/// Where the chain data comes from, and so what the wallet can say about
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The wallet's own full node on this computer. The node has validated
    /// every block itself, so its answers about state (unspent outputs,
    /// name records) are validated state and not a stranger's claim.
    /// Accepted only for exactly one node on a loopback address. The
    /// client still verifies headers and everything headers commit to.
    LocalFullNode,
    /// One or several nodes that are not trusted: every header is verified
    /// (linkage, proof of work, difficulty, time, MMR root) and filters,
    /// blocks and payouts are checked against verified headers. What
    /// headers do not commit to stays a claim, and is reported as one.
    RemoteLight,
}

/// How far an answer was verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verification {
    /// Validated state of the user's own full node ([`Mode::LocalFullNode`]).
    /// Trusted: that node, and the computer it runs on.
    OwnNode,
    /// The header is linked to the genesis block through headers that each
    /// satisfy every header rule. Trusted: that the heaviest chain shown is
    /// the heaviest that exists.
    HeaderVerified,
    /// The bytes are the compact filter a verified header commits to.
    /// Trusted: that the filter lists the right elements (a consensus rule
    /// full nodes check; vouched for by the proof of work).
    FilterVerified,
    /// The block is exactly the body a verified header commits to
    /// (`tx_root`, `witness_root`, `share_root`). Trusted: that the block is
    /// valid (no signature, input or reward was checked here).
    BlockVerified,
    /// The payout list is the one a verified header commits to
    /// (`payout_digest`). Trusted: that the amounts follow the reward rule.
    PayoutsVerified,
    /// The output was proven to be created in a verified block (its
    /// transaction is in the block, or it is in the block's committed
    /// payout list). Trusted: that it is still unspent, which is the
    /// node's statement; headers commit to no set of unspent outputs.
    InclusionProven,
    /// A Q-ID answer, verified as far as the light client's level says
    /// (`docs/spec/light-client.md` section 9).
    Name(NameLevel),
    /// A node's statement that nothing here could check.
    Claim,
}

/// The kinds of answers a [`NodeSource`] gives, for
/// [`NodeSource::verification_of`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Tip,
    Header,
    Filter,
    Block,
    Payouts,
    /// An unspent output ([`ChainSource::utxo`]).
    Utxo,
    /// A name record ([`ChainSource::name_record`]).
    NameRecord,
    FeeEstimate,
    /// The archive routes by address and the name history.
    Index,
    /// A mining account, the mempool, a transaction's status.
    NodeState,
}

/// A value with the level it was verified to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified<T> {
    pub value: T,
    pub level: Verification,
}

/// What a node contributed to the last header synchronisation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeOutcome {
    /// Not asked yet.
    NotAsked,
    /// Its tip is the verified tip.
    Agrees,
    /// Its headers were verified and became the verified chain.
    Adopted { headers: usize },
    /// Its tip is an earlier block of the verified chain.
    Behind,
    /// Its chain is another one and does not carry more work.
    LighterFork,
    /// It could not answer.
    Unavailable(String),
    /// It served data that failed verification.
    Dropped(String),
}

/// One node of a [`NodeSource`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeStatus {
    pub url: String,
    /// Why the node is no longer asked, once it served data that failed
    /// verification. It stays dropped for the life of the `NodeSource`.
    pub dropped: Option<String>,
    pub last: NodeOutcome,
}

/// The verified chain after a synchronisation, and what each node said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncStatus {
    pub tip: ChainTip,
    /// Total work of the verified chain.
    pub verified_work: u128,
    /// Whether the verified chain changed in this run.
    pub changed: bool,
    pub nodes: Vec<NodeStatus>,
    /// Nodes whose advertised height and hash both match the verified tip.
    /// An interrupted download can advance the verified chain without
    /// establishing agreement with the node that supplied those headers.
    pub agreeing: usize,
    /// Nodes that have not been dropped.
    pub usable: usize,
}

/// Whether a node's refusal of a submission says that it has the
/// transaction: `already_known` (in its pool) or `already_confirmed` (in a
/// block of its chain).
pub fn node_has_it(rule: &str) -> bool {
    matches!(rule, "already_known" | "already_confirmed")
}

/// The state of a Q-ID name with the level it was verified to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedName {
    pub name: String,
    pub state: NameStatus,
    /// The commitment that owns the name, while a record is live.
    pub owner: Option<Hash32>,
    /// The commitment a payment to the name goes to. Set only while the
    /// name is active: a name in its grace period does not resolve.
    pub target: Option<Hash32>,
    pub record: Option<NameRecord>,
    /// Height of the verified tip the answer is for.
    pub as_of: u64,
    pub level: Verification,
    /// Whether the registration height and the expiry of `record` follow
    /// from the verified chain (or from the user's own full node). `false`
    /// means they are what a node claimed: such an answer must not decide a
    /// payment. With the default name mode a remote answer is always
    /// derived; only [`ResolveMode::Quick`] can give a claimed one.
    pub expiry_derived: bool,
}

/// How a [`NodeSource`] is set up.
#[derive(Clone, Debug)]
pub struct NodeSourceOptions {
    pub http: ClientOptions,
    /// Keep the verified headers in this file, so that a restart does not
    /// verify them again. In memory only when `None`.
    pub header_file: Option<PathBuf>,
    /// Ask every node for a sampled proof of its tip before downloading
    /// headers. It changes the order and cost of a run, never what is
    /// accepted. Off by default: a node whose tip moves twice during the
    /// request would be taken for a liar.
    pub precheck: bool,
    /// How far a name is verified in [`Mode::RemoteLight`]. The default,
    /// `Current`, also examines every filter since the record's block.
    pub name_mode: ResolveMode,
}

impl Default for NodeSourceOptions {
    fn default() -> Self {
        Self {
            http: ClientOptions::default(),
            header_file: None,
            precheck: false,
            name_mode: ResolveMode::Current,
        }
    }
}

struct Node {
    client: NodeClient,
    link: Rc<SourceLink>,
    /// Index of this node's source inside the light client.
    slot: usize,
    /// A header synchronisation that fails verification is repeated once
    /// before the node is dropped (see `Engine::refresh`).
    retry_left: bool,
    dropped: Option<String>,
    last: NodeOutcome,
}

/// Everything that lives on the worker thread.
struct Engine {
    mode: Mode,
    network: Network,
    params: ChainParams,
    light: LightClient,
    hashes: Rc<ChainHashes>,
    nodes: Vec<Node>,
    precheck: bool,
    name_mode: ResolveMode,
    /// Verified filters by height, with the hash of their block.
    filters: HashMap<u64, (Hash32, Vec<u8>)>,
    changed_last: bool,
}

const FILTER_CACHE_MAX: usize = 8192;

fn outcome_of(o: &SourceOutcome) -> NodeOutcome {
    match o {
        SourceOutcome::Agrees => NodeOutcome::Agrees,
        SourceOutcome::Adopted { headers } => NodeOutcome::Adopted { headers: *headers },
        SourceOutcome::Behind => NodeOutcome::Behind,
        SourceOutcome::LighterFork { .. } => NodeOutcome::LighterFork,
        SourceOutcome::Unavailable(m) => NodeOutcome::Unavailable(m.clone()),
        SourceOutcome::Dropped(m) => NodeOutcome::Dropped(m.clone()),
    }
}

fn from_light(e: LightError) -> ClientError {
    match e {
        LightError::Request(m) => ClientError::Config(m),
        LightError::Unavailable(m) if m.starts_with("no source is left") => {
            ClientError::NoNode("every node was dropped".into())
        }
        other => other.into(),
    }
}

impl Engine {
    fn new(
        network: Network,
        mode: Mode,
        clients: Vec<NodeClient>,
        options: &NodeSourceOptions,
    ) -> Result<Self> {
        let params = network.params();
        let mut light = match &options.header_file {
            Some(path) => LightClient::open(params.clone(), path),
            None => LightClient::new(params.clone()),
        }
        .map_err(|e| ClientError::Config(format!("verified header chain: {e}")))?;
        let hashes = ChainHashes::new();
        hashes.update(light.chain());
        let mut nodes = Vec::with_capacity(clients.len());
        for client in clients {
            let link = Rc::new(SourceLink {
                hashes: hashes.clone(),
                ..SourceLink::default()
            });
            let slot = light.add_source(Box::new(HttpSource::linked(
                client.clone(),
                network,
                link.clone(),
            )));
            nodes.push(Node {
                client,
                link,
                slot,
                retry_left: true,
                dropped: None,
                last: NodeOutcome::NotAsked,
            });
        }
        Ok(Self {
            mode,
            network,
            params,
            light,
            hashes,
            nodes,
            precheck: options.precheck,
            name_mode: options.name_mode,
            filters: HashMap::new(),
            changed_last: false,
        })
    }

    fn tip(&self) -> ChainTip {
        ChainTip {
            height: self.light.chain().height(),
            hash: self.light.chain().tip_hash(),
        }
    }

    fn drop_node(&mut self, i: usize, reason: String) {
        if let Some(n) = self.nodes.get_mut(i)
            && n.dropped.is_none()
        {
            n.link.dropped.set(true);
            n.last = NodeOutcome::Dropped(reason.clone());
            n.dropped = Some(reason);
        }
    }

    /// Takes over the light client's verdicts: a source it dropped while
    /// serving filters, blocks, payouts or name records is dropped here.
    fn reconcile(&mut self) {
        let verdicts = self.light.sources();
        let faults: Vec<(usize, String)> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.dropped.is_none())
            .filter_map(|(i, n)| {
                let (_, reason) = verdicts.get(n.slot)?;
                Some((i, reason.clone()?))
            })
            .collect();
        for (i, reason) in faults {
            self.drop_node(i, reason);
        }
    }

    fn usable(&self) -> Vec<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.dropped.is_none())
            .map(|(i, _)| i)
            .collect()
    }

    fn no_node(&self, what: &str) -> ClientError {
        if self.usable().is_empty() {
            ClientError::NoNode(format!(
                "every node was dropped or none was given; nothing can serve {what}"
            ))
        } else {
            ClientError::unavailable(format!("no node could serve {what}"))
        }
    }

    /// Runs `f` against the usable nodes in order until one answers. A node
    /// whose answer is malformed is dropped.
    fn first<T>(&mut self, what: &str, f: impl Fn(&NodeClient) -> Result<T>) -> Result<T> {
        let mut last: Option<ClientError> = None;
        for i in self.usable() {
            let Some(client) = self.nodes.get(i).map(|n| n.client.clone()) else {
                continue;
            };
            match f(&client) {
                Ok(v) => return Ok(v),
                Err(e) if e.is_fault() => self.drop_node(i, e.to_string()),
                Err(e @ (ClientError::Config(_) | ClientError::Rejected { .. })) => return Err(e),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| self.no_node(what)))
    }

    /// One header synchronisation over every usable node.
    ///
    /// A node whose headers fail verification is dropped, with one
    /// exception. A node that moves to another branch between two requests
    /// of one download serves headers that do not link, and that cannot be
    /// told from a forged batch. So when a node fails and **the tip it
    /// reports has changed since the run began**, it is asked once more.
    /// A node whose tip did not move had no such excuse and is dropped at
    /// once. In the second run the node must either have its headers
    /// verified, or, if its tip is by then on the verified chain, serve the
    /// headers below that tip exactly as verified. A second failure drops
    /// it. Nothing from a failed run is ever kept, and a run in which the
    /// node agrees with the verified chain gives the one retry back.
    fn refresh(&mut self) -> SyncStatus {
        let opts = if self.precheck {
            SyncOptions::at(qubiqoin_core::now())
        } else {
            SyncOptions::at(qubiqoin_core::now()).without_precheck()
        };
        let mut changed = false;
        let mut retried: Vec<usize> = Vec::new();
        for attempt in 0..2 {
            let report = self.light.sync_with(opts);
            changed |= report.changed;
            let mut readd: Vec<usize> = Vec::new();
            for (i, n) in self.nodes.iter_mut().enumerate() {
                if n.dropped.is_some() {
                    continue;
                }
                let Some((_, outcome)) = report.sources.get(n.slot) else {
                    continue;
                };
                match outcome {
                    SourceOutcome::Dropped(reason) => {
                        // Did the node's tip move while it was being read?
                        let before = n.link.last_tip.get();
                        let moved = attempt == 0
                            && n.retry_left
                            && n.client
                                .info()
                                .is_ok_and(|now| Some((now.height, now.tip)) != before);
                        if moved {
                            n.retry_left = false;
                            readd.push(i);
                        } else {
                            n.link.dropped.set(true);
                            n.dropped = Some(reason.clone());
                            n.last = NodeOutcome::Dropped(reason.clone());
                        }
                    }
                    other => {
                        if matches!(other, SourceOutcome::Agrees | SourceOutcome::Adopted { .. })
                            && !retried.contains(&i)
                        {
                            n.retry_left = true;
                        }
                        n.last = outcome_of(other);
                    }
                }
            }
            for i in &readd {
                let Some(n) = self.nodes.get_mut(*i) else {
                    continue;
                };
                n.slot = self.light.add_source(Box::new(HttpSource::linked(
                    n.client.clone(),
                    self.network,
                    n.link.clone(),
                )));
            }
            if readd.is_empty() {
                break;
            }
            retried = readd;
        }
        // A retried node that ended on the verified chain without having
        // its headers verified again must serve them as verified.
        for i in retried {
            if let Some(reason) = self.contradicts_its_tip(i) {
                self.drop_node(i, reason);
            }
        }
        if changed {
            self.hashes.update(self.light.chain());
            // Filters of blocks that left the chain are of no use.
            let chain = self.light.chain();
            self.filters
                .retain(|height, (hash, _)| chain.contains(*height, hash));
        }
        self.changed_last = changed;
        self.status(changed)
    }

    /// For a node whose reported tip is on the verified chain: whether the
    /// headers it serves just below that tip differ from the verified ones.
    /// A tip commits to every block before it, so a difference is a
    /// contradiction, not another branch.
    fn contradicts_its_tip(&self, i: usize) -> Option<String> {
        let n = self.nodes.get(i).filter(|n| n.dropped.is_none())?;
        let (height, hash) = n.link.last_tip.get()?;
        let chain = self.light.chain();
        if !chain.contains(height, &hash) {
            return None;
        }
        let count = height
            .saturating_sub(chain.start_height())
            .saturating_add(1)
            .min(64);
        let from = height + 1 - count;
        let served = match n.client.headers(from, count as u32) {
            Ok(h) => h,
            Err(e) if e.is_fault() => return Some(e.to_string()),
            Err(_) => return None,
        };
        served
            .iter()
            .any(|h| chain.header(h.height) != Some(h))
            .then(|| "the node serves headers that contradict the tip it reports".to_string())
    }

    fn status(&self, changed: bool) -> SyncStatus {
        let tip = self.tip();
        let nodes: Vec<NodeStatus> = self
            .nodes
            .iter()
            .map(|n| NodeStatus {
                url: n.client.url(),
                dropped: n.dropped.clone(),
                // The light client can adopt a verified prefix when a later
                // batch times out. Keep the progress for the next refresh,
                // but never present that prefix as the node's advertised tip.
                last: match &n.last {
                    NodeOutcome::Agrees | NodeOutcome::Adopted { .. }
                        if n.link.last_tip.get() != Some((tip.height, tip.hash)) =>
                    {
                        NodeOutcome::Unavailable(
                            "the node's advertised tip has not been verified".into(),
                        )
                    }
                    last => last.clone(),
                },
            })
            .collect();
        SyncStatus {
            tip,
            verified_work: self.light.chain().work(),
            changed,
            agreeing: nodes
                .iter()
                .filter(|n| matches!(n.last, NodeOutcome::Agrees | NodeOutcome::Adopted { .. }))
                .count(),
            usable: nodes.iter().filter(|n| n.dropped.is_none()).count(),
            nodes,
        }
    }

    fn header(&self, height: u64) -> Option<BlockHeader> {
        self.light.chain().header(height).cloned()
    }

    fn headers(&self, from: u64, count: u32) -> Vec<BlockHeader> {
        let chain = self.light.chain();
        (from..from.saturating_add(u64::from(count)))
            .map_while(|h| chain.header(h).cloned())
            .collect()
    }

    /// The filter of the verified block at `height`, as bytes.
    fn filter(&mut self, height: u64) -> Result<Option<Vec<u8>>> {
        let chain = self.light.chain();
        let Some(hash) = chain.hash_at(height) else {
            return Ok(None);
        };
        if let Some((h, bytes)) = self.filters.get(&height)
            && *h == hash
        {
            return Ok(Some(bytes.clone()));
        }
        let tip = chain.height();
        let count = (tip - height + 1).min(u64::from(MAX_FILTERS_PER_REQUEST)) as u32;
        // The light client checks every filter against its verified header
        // and drops a node whose filter does not match.
        let result = self.light.filters(height, count);
        self.reconcile();
        result.map_err(from_light)?;
        if self.filters.len() + count as usize > FILTER_CACHE_MAX {
            self.filters.clear();
        }
        // The light client hands back decoded filters; the bytes are the
        // ones the answering node served. They are taken only if they hash
        // to the verified header's `filter_hash`.
        let chain = self.light.chain();
        for h in height..height.saturating_add(u64::from(count)) {
            let (Some(header), Some(hash)) = (chain.header(h), chain.hash_at(h)) else {
                continue;
            };
            let bytes = self.nodes.iter().find_map(|n| {
                let served = n.link.served_filters.borrow();
                served
                    .get(&h)
                    .filter(|b| filter_hash(b) == header.filter_hash)
                    .cloned()
            });
            if let Some(bytes) = bytes {
                self.filters.insert(h, (hash, bytes));
            }
        }
        match self.filters.get(&height) {
            Some((h, bytes)) if *h == hash => Ok(Some(bytes.clone())),
            _ => Err(self.no_node("a verified filter")),
        }
    }

    fn block(&mut self, height: u64) -> Result<Option<Block>> {
        if self.light.chain().header(height).is_none() {
            return Ok(None);
        }
        let result = self.light.block(height);
        self.reconcile();
        result.map(Some).map_err(from_light)
    }

    fn payouts(&mut self, height: u64) -> Result<Option<Vec<(OutPoint, Payout)>>> {
        let Some(header) = self.light.chain().header(height) else {
            return Ok(None);
        };
        if header.payout_digest == payout_digest(&[]) {
            return Ok(Some(Vec::new()));
        }
        let result = self.light.payouts(height);
        self.reconcile();
        result.map(Some).map_err(from_light)
    }

    /// The transaction `txid` as a node serves it, accepted only if it
    /// hashes to `txid`.
    fn transaction(&mut self, txid: &Hash32) -> Result<Option<Transaction>> {
        let txid = *txid;
        self.first("the transaction", move |c| {
            let Some(raw) = c.raw_tx(&txid)? else {
                return Ok(None);
            };
            let tx = Transaction::from_bytes(&raw)
                .map_err(|_| ClientError::invalid("the transaction does not decode"))?;
            if tx.txid() != txid {
                return Err(ClientError::invalid("another transaction was served"));
            }
            Ok(Some(tx))
        })
    }

    fn state_level(&self, light: Verification) -> Verification {
        match self.mode {
            Mode::LocalFullNode => Verification::OwnNode,
            Mode::RemoteLight => light,
        }
    }

    /// Turns a node's description of an unspent output into the output
    /// itself, proven as far as the mode allows.
    fn prove_output(&mut self, info: &UtxoInfo) -> Result<Utxo> {
        let outpoint = info.outpoint;
        let lied = |m: &str| ClientError::invalid(format!("unspent output: {m}"));
        if info.reward {
            if self.mode == Mode::RemoteLight {
                // A reward output exists only in the committed payout list
                // of its block, and its outpoint commits to that block.
                let payouts = self
                    .payouts(info.height)?
                    .ok_or_else(|| lied("a reward of a block that is not verified"))?;
                let Some((_, p)) = payouts.iter().find(|(o, _)| *o == outpoint) else {
                    return Err(lied("the verified block pays no such reward"));
                };
                return Ok(Utxo {
                    output: TxOut::Pay {
                        value: p.value,
                        commitment: p.owner,
                    },
                    height: info.height,
                    reward: true,
                });
            }
            let address = info
                .output
                .address
                .as_deref()
                .and_then(|a| Address::decode_for(self.network, a).ok())
                .ok_or_else(|| lied("a reward without an address"))?;
            return Ok(Utxo {
                output: TxOut::Pay {
                    value: info.output.value,
                    commitment: address.commitment,
                },
                height: info.height,
                reward: true,
            });
        }
        // An output of a transaction: the transaction's id fixes it.
        let Some(tx) = self.transaction(&outpoint.txid)? else {
            return Err(ClientError::unavailable(
                "the transaction of the output could not be served",
            ));
        };
        let Some(output) = tx
            .outputs
            .get(outpoint.index as usize)
            .filter(|o| o.is_spendable())
            .cloned()
        else {
            return Err(lied("the transaction has no such spendable output"));
        };
        if self.mode == Mode::RemoteLight {
            let block = self
                .block(info.height)?
                .ok_or_else(|| lied("an output of a block that is not verified"))?;
            if !block.txs.iter().any(|t| t.txid() == outpoint.txid) {
                return Err(lied("the verified block does not hold its transaction"));
            }
        }
        Ok(Utxo {
            output,
            height: info.height,
            reward: false,
        })
    }

    fn utxo(&mut self, outpoint: &OutPoint) -> Result<Verified<Option<Utxo>>> {
        let level = self.state_level(Verification::InclusionProven);
        let tip = self.light.chain().height();
        // Every usable node is asked: "unspent" is a statement, and
        // statements can at least be compared.
        let mut answers: Vec<(usize, Option<UtxoInfo>)> = Vec::new();
        let mut last: Option<ClientError> = None;
        for i in self.usable() {
            let Some(client) = self.nodes.get(i).map(|n| n.client.clone()) else {
                continue;
            };
            match client.utxo(outpoint) {
                Ok(a) => answers.push((i, a)),
                Err(e) if e.is_fault() => self.drop_node(i, e.to_string()),
                Err(e) => last = Some(e),
            }
        }
        let Some((first_node, first)) = answers.first().cloned() else {
            return Err(last.unwrap_or_else(|| self.no_node("the output")));
        };
        let same = |a: &Option<UtxoInfo>, b: &Option<UtxoInfo>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.height == b.height && a.reward == b.reward && a.output.value == b.output.value
            }
            _ => false,
        };
        if answers.iter().any(|(_, a)| !same(a, &first)) {
            return Err(ClientError::unavailable(
                "the nodes disagree about this output; one of them is behind or wrong",
            ));
        }
        let Some(info) = first else {
            return Ok(Verified { value: None, level });
        };
        if info.height > tip {
            return Err(ClientError::unavailable(
                "the output is in a block that is not verified yet; synchronise first",
            ));
        }
        match self.prove_output(&info) {
            Ok(u) => Ok(Verified {
                value: Some(u),
                level,
            }),
            Err(e) => {
                if e.is_fault() {
                    self.drop_node(first_node, e.to_string());
                }
                Err(e)
            }
        }
    }

    /// The NAME output at `outpoint` for `name`, from its transaction.
    fn name_output(&mut self, outpoint: &OutPoint, name: &[u8]) -> Result<TxOut> {
        let Some(tx) = self.transaction(&outpoint.txid)? else {
            return Err(ClientError::unavailable(
                "the transaction of the name record could not be served",
            ));
        };
        match tx.outputs.get(outpoint.index as usize) {
            Some(out @ TxOut::Name { name: n, .. }) if n.as_slice() == name => Ok(out.clone()),
            _ => Err(ClientError::invalid(
                "the record's outpoint is not a NAME output for the name",
            )),
        }
    }

    fn name_record(&mut self, name: &[u8]) -> Result<Verified<Option<NameInfo>>> {
        if !qubiqoin_core::names::is_valid_name(name) {
            return Err(ClientError::Config("malformed name".into()));
        }
        if self.mode == Mode::LocalFullNode {
            let name_owned = name.to_vec();
            let found = self.first("the name record", move |c| {
                let answer = c.name(&name_owned)?;
                let (Some(outpoint), Some(registered), Some(expiry)) =
                    (answer.outpoint, answer.registered, answer.expiry)
                else {
                    return Ok(None);
                };
                let Some(utxo) = c.utxo(&outpoint)? else {
                    return Err(ClientError::unavailable(
                        "the record of the name moved while it was being read",
                    ));
                };
                Ok(Some((
                    NameRecord {
                        outpoint,
                        expiry,
                        registered,
                    },
                    utxo.height,
                )))
            })?;
            let Some((record, height)) = found else {
                return Ok(Verified {
                    value: None,
                    level: Verification::OwnNode,
                });
            };
            let output = self.name_output(&record.outpoint, name)?;
            return Ok(Verified {
                value: Some(NameInfo {
                    record,
                    output,
                    height,
                }),
                level: Verification::OwnNode,
            });
        }
        let result = self.light.resolve_name(name, self.name_mode);
        self.reconcile();
        let resolution = result.map_err(from_light)?;
        let level = Verification::Name(resolution.level);
        let Some(rec) = resolution.record else {
            return Ok(Verified { value: None, level });
        };
        let output = self.name_output(&rec.outpoint, name)?;
        match &output {
            TxOut::Name {
                commitment, target, ..
            } if *commitment == rec.owner && *target == rec.target => {}
            _ => {
                return Err(ClientError::invalid(
                    "the name record and its output contradict each other",
                ));
            }
        }
        Ok(Verified {
            value: Some(NameInfo {
                record: NameRecord {
                    outpoint: rec.outpoint,
                    expiry: rec.expiry,
                    registered: rec.registered,
                },
                output,
                height: rec.height,
            }),
            level,
        })
    }

    fn resolve_name(&mut self, name: &[u8]) -> Result<ResolvedName> {
        let as_of = self.light.chain().height();
        let text = String::from_utf8_lossy(name).into_owned();
        if self.mode == Mode::LocalFullNode {
            let name_owned = name.to_vec();
            let answer = self.first("the name", move |c| c.name(&name_owned))?;
            let commitment = |a: &Option<Address>| -> Result<Option<Hash32>> {
                match a {
                    Some(a) if a.network != self.network => Err(ClientError::invalid(
                        "a name address is for another network",
                    )),
                    Some(a) => Ok(Some(a.commitment)),
                    None => Ok(None),
                }
            };
            let record = match (answer.outpoint, answer.registered, answer.expiry) {
                (Some(outpoint), Some(registered), Some(expiry)) => Some(NameRecord {
                    outpoint,
                    expiry,
                    registered,
                }),
                _ => None,
            };
            return Ok(ResolvedName {
                name: text,
                state: answer.state,
                owner: commitment(&answer.owner)?,
                target: match answer.state {
                    NameStatus::Active => commitment(&answer.target)?,
                    _ => None,
                },
                record,
                as_of,
                level: Verification::OwnNode,
                expiry_derived: true,
            });
        }
        let result = self.light.resolve_name(name, self.name_mode);
        self.reconcile();
        let r = result.map_err(from_light)?;
        // The node's own state is for the next block; so is this one.
        let next = as_of.saturating_add(1);
        let state = match &r.record {
            Some(rec) if next <= rec.expiry => NameStatus::Active,
            Some(rec) if next <= rec.expiry.saturating_add(self.params.qid_grace) => {
                NameStatus::Grace
            }
            _ if next < self.params.qid_open_height => NameStatus::OpeningSoon,
            _ => NameStatus::Available,
        };
        let live = matches!(state, NameStatus::Active | NameStatus::Grace);
        Ok(ResolvedName {
            name: text,
            state,
            owner: r.record.filter(|_| live).map(|rec| rec.owner),
            target: r
                .record
                .filter(|_| state == NameStatus::Active)
                .map(|rec| rec.target),
            record: r.record.filter(|_| live).map(|rec| NameRecord {
                outpoint: rec.outpoint,
                expiry: rec.expiry,
                registered: rec.registered,
            }),
            as_of,
            level: Verification::Name(r.level),
            // A record that is not live is not used; a live one counts only
            // with an expiry the chain gives.
            expiry_derived: r.record.is_none_or(|rec| rec.expiry_derived),
        })
    }

    /// The fee estimate: with several nodes the median of their answers,
    /// field by field, so that one node cannot name the price. It stays a
    /// claim; callers bound it (the daemon's `maxfeerate`).
    fn fee_estimate(&mut self) -> Result<FeeEstimate> {
        let mut answers: Vec<FeeEstimate> = Vec::new();
        let mut last: Option<ClientError> = None;
        for i in self.usable() {
            let Some(client) = self.nodes.get(i).map(|n| n.client.clone()) else {
                continue;
            };
            match client.fee() {
                Ok(f) => answers.push(FeeEstimate {
                    min_relay: f.min_relay,
                    next: f.next,
                    six: f.six,
                    day: f.day,
                }),
                Err(e) if e.is_fault() => self.drop_node(i, e.to_string()),
                Err(e) => last = Some(e),
            }
        }
        if answers.is_empty() {
            return Err(last.unwrap_or_else(|| self.no_node("a fee estimate")));
        }
        // The lower of the two middle values for an even count.
        let median = |pick: fn(&FeeEstimate) -> u64| -> u64 {
            let mut values: Vec<u64> = answers.iter().map(pick).collect();
            values.sort_unstable();
            values
                .get((values.len() - 1) / 2)
                .copied()
                .unwrap_or_default()
        };
        Ok(FeeEstimate {
            min_relay: median(|f| f.min_relay),
            next: median(|f| f.next),
            six: median(|f| f.six),
            day: median(|f| f.day),
        })
    }

    /// Hands the transaction to every usable node.
    ///
    /// * `Ok`: at least one node has the transaction: it took it now, or it
    ///   answered that it has it already (`already_known`, in its pool;
    ///   `already_confirmed`, in a block).
    /// * `Err(Rejected)`: every node that was asked refused the transaction
    ///   by a rule, and there was at least one. None of them holds it.
    /// * Any other error: at least one node did not say what it did with
    ///   the transaction (no answer, a broken connection, an error status,
    ///   an answer that fails a check). **It may have it.** The caller must
    ///   not treat the transaction as not sent.
    fn submit(&mut self, tx: &Transaction) -> Result<Hash32> {
        let raw = tx.to_bytes();
        let txid = tx.txid();
        let mut accepted = false;
        let mut rejected: Option<ClientError> = None;
        let mut unknown: Option<ClientError> = None;
        for i in self.usable() {
            let Some(client) = self.nodes.get(i).map(|n| n.client.clone()) else {
                continue;
            };
            match client.submit_tx(&raw) {
                Ok(id) if id == txid => accepted = true,
                Ok(_) => {
                    let why = "the node answered a submission with another transaction id";
                    self.drop_node(i, why.into());
                    unknown = unknown.or(Some(ClientError::unavailable(why)));
                }
                Err(ClientError::Rejected { rule, .. }) if node_has_it(&rule) => accepted = true,
                Err(e @ ClientError::Rejected { .. }) => rejected = rejected.or(Some(e)),
                Err(e) if e.is_fault() => {
                    self.drop_node(i, e.to_string());
                    unknown = unknown.or(Some(ClientError::unavailable(e.to_string())));
                }
                Err(e) => unknown = unknown.or(Some(e)),
            }
        }
        if accepted {
            return Ok(txid);
        }
        // An outcome that is not known outweighs a refusal: the node that
        // did not answer may hold the transaction.
        Err(unknown
            .or(rejected)
            .unwrap_or_else(|| self.no_node("the submission")))
    }

    /// Whether any node knows the transaction, in its pool or in a block.
    ///
    /// * `Ok(Some)`: a node knows it (the first that says so).
    /// * `Ok(None)`: **every** usable node answered, and none knows it.
    /// * `Err`: no node knows it and at least one could not be asked, so
    ///   nothing can be concluded.
    fn tx_seen(&mut self, txid: &Hash32) -> Result<Option<TxInfo>> {
        let mut silent: Option<ClientError> = None;
        let nodes = self.usable();
        if nodes.is_empty() {
            return Err(self.no_node("the transaction"));
        }
        for i in nodes {
            let Some(client) = self.nodes.get(i).map(|n| n.client.clone()) else {
                continue;
            };
            match client.tx(txid) {
                Ok(Some(info)) => return Ok(Some(info)),
                Ok(None) => {}
                Err(e) if e.is_fault() => {
                    self.drop_node(i, e.to_string());
                    silent = silent.or(Some(ClientError::unavailable(e.to_string())));
                }
                Err(e) => silent = silent.or(Some(e)),
            }
        }
        match silent {
            Some(e) => Err(e),
            None => Ok(None),
        }
    }

    fn name_history(&mut self, name: &[u8], limit: usize) -> Result<Option<Vec<NameEvent>>> {
        let name_owned = name.to_vec();
        let network = self.network;
        let r = self.first("the name history", move |c| {
            let events = match c.name_history(&name_owned) {
                Ok(e) => e,
                Err(ClientError::NotAvailable) => return Ok(None),
                Err(e) => return Err(e),
            };
            let mut out = Vec::new();
            for e in events.into_iter().take(limit) {
                if e.owner.network != network || e.target.network != network {
                    return Err(ClientError::invalid(
                        "a name address is for another network",
                    ));
                }
                out.push(NameEvent {
                    height: e.height,
                    op: e.op,
                    owner: e.owner.commitment,
                    target: e.target.commitment,
                });
            }
            Ok(Some(out))
        })?;
        Ok(r)
    }

    fn address_utxos(&mut self, commitment: &Hash32) -> Result<Option<Vec<(OutPoint, Utxo)>>> {
        let address = Address::new(self.network, *commitment).encode();
        let pages = self.first("the address index", move |c| {
            let mut all: Vec<UtxoInfo> = Vec::new();
            let mut cursor: Option<String> = None;
            // At most 50 pages of 200: a wallet that needs more should scan.
            for _ in 0..50 {
                let page = match c.address_utxos(PrivacyReducing, &address, cursor.as_deref()) {
                    Ok(p) => p,
                    Err(ClientError::NotAvailable) => return Ok(None),
                    Err(e) => return Err(e),
                };
                all.extend(page.items);
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            Ok(Some(all))
        })?;
        let Some(infos) = pages else {
            return Ok(None);
        };
        let mut out = Vec::with_capacity(infos.len());
        for info in infos {
            // Listed outputs are a node's statement; only what an outpoint
            // itself fixes is checked (the bytes of a transaction output).
            let utxo = match info.output.kind.as_str() {
                "pay" => Utxo {
                    output: TxOut::Pay {
                        value: info.output.value,
                        commitment: *commitment,
                    },
                    height: info.height,
                    reward: info.reward,
                },
                _ => {
                    let Some(tx) = self.transaction(&info.outpoint.txid)? else {
                        continue;
                    };
                    let Some(output) = tx.outputs.get(info.outpoint.index as usize).cloned() else {
                        continue;
                    };
                    Utxo {
                        output,
                        height: info.height,
                        reward: false,
                    }
                }
            };
            out.push((info.outpoint, utxo));
        }
        Ok(Some(out))
    }

    fn address_history(&mut self, commitment: &Hash32) -> Result<Option<Vec<(Hash32, u64)>>> {
        let address = Address::new(self.network, *commitment).encode();
        self.first("the address index", move |c| {
            let mut all: Vec<(Hash32, u64)> = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..50 {
                let page = match c.address_txs(PrivacyReducing, &address, cursor.as_deref()) {
                    Ok(p) => p,
                    Err(ClientError::NotAvailable) => return Ok(None),
                    Err(e) => return Err(e),
                };
                all.extend(page.items.iter().map(|t| (t.txid, t.height)));
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            Ok(Some(all))
        })
    }
}

type Job = Box<dyn FnOnce(&mut Engine) + Send>;

/// A wallet's view of the chain over one or several nodes.
///
/// `NodeSource` implements [`ChainSource`], so a
/// [`qubiqoin_wallet_core::Wallet`] can synchronise, plan, validate and
/// broadcast through it. It is `Send` and `Sync`; its work is done on one
/// thread of its own, one request at a time.
///
/// **The verified chain moves only in [`NodeSource::refresh`].** Between two
/// calls every answer is for the same chain, so a wallet that synchronised
/// stays synchronised while it signs. Call `refresh` (or
/// [`NodeSource::sync_wallet`]) whenever the wallet should catch up.
pub struct NodeSource {
    mode: Mode,
    network: Network,
    jobs: Mutex<mpsc::Sender<Job>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl core::fmt::Debug for NodeSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NodeSource")
            .field("mode", &self.mode)
            .field("network", &self.network)
            .finish()
    }
}

impl NodeSource {
    /// A source over the nodes at `urls`.
    ///
    /// [`Mode::LocalFullNode`] is accepted only for exactly one URL whose
    /// host is this computer (`127.0.0.0/8`, `::1`, `localhost`); a remote
    /// node is never treated as the user's own. Nothing is asked of any
    /// node here: the first [`NodeSource::refresh`] does that.
    pub fn new(
        network: Network,
        urls: &[String],
        mode: Mode,
        options: NodeSourceOptions,
    ) -> Result<Self> {
        if !network.params().is_launched() {
            return Err(ClientError::Config(format!(
                "{} has not launched: its genesis block is not frozen",
                network.as_str()
            )));
        }
        if urls.is_empty() {
            return Err(ClientError::Config("no node was given".into()));
        }
        let mut clients = Vec::with_capacity(urls.len());
        for url in urls {
            let client = NodeClient::with_options(url, &options.http)?;
            if clients.iter().any(|c: &NodeClient| c.url() == client.url()) {
                return Err(ClientError::Config("the same node was given twice".into()));
            }
            clients.push(client);
        }
        if mode == Mode::LocalFullNode
            && !(clients.len() == 1 && clients.iter().all(NodeClient::is_loopback))
        {
            return Err(ClientError::Config(
                "the local full node mode is for exactly one node on this computer".into(),
            ));
        }
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (ready, started) = mpsc::channel::<Result<()>>();
        let worker = std::thread::Builder::new()
            .name("qubiqoin-chain".into())
            .spawn(move || {
                // The light client is not `Send`: it is built and used here.
                let mut engine = match Engine::new(network, mode, clients, &options) {
                    Ok(e) => {
                        let _ = ready.send(Ok(()));
                        e
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                while let Ok(job) = inbox.recv() {
                    job(&mut engine);
                }
            })
            .map_err(|e| ClientError::Config(format!("cannot start the chain thread: {e}")))?;
        started
            .recv()
            .map_err(|_| ClientError::Config("the chain thread did not start".into()))??;
        Ok(Self {
            mode,
            network,
            jobs: Mutex::new(jobs),
            worker: Mutex::new(Some(worker)),
        })
    }

    /// The wallet's own full node at `url` (a loopback address).
    pub fn local(network: Network, url: &str) -> Result<Self> {
        Self::new(
            network,
            &[url.to_string()],
            Mode::LocalFullNode,
            NodeSourceOptions::default(),
        )
    }

    /// Untrusted nodes at `urls`, verified as a light client verifies.
    pub fn remote(network: Network, urls: &[String]) -> Result<Self> {
        Self::new(
            network,
            urls,
            Mode::RemoteLight,
            NodeSourceOptions::default(),
        )
    }

    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Engine) -> T + Send + 'static,
    ) -> Result<T> {
        let stopped = || ClientError::unavailable("the chain thread stopped");
        let (answer, wait) = mpsc::channel::<T>();
        let job: Job = Box::new(move |engine| {
            let _ = answer.send(f(engine));
        });
        self.jobs
            .lock()
            .map_err(|_| stopped())?
            .send(job)
            .map_err(|_| stopped())?;
        wait.recv().map_err(|_| stopped())
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn network(&self) -> Network {
        self.network
    }

    /// The level an answer of the given kind is verified to in this mode.
    /// For an unspent output and a name the level of one particular answer
    /// is returned with it by [`NodeSource::utxo_verified`] and
    /// [`NodeSource::resolve_name`].
    pub fn verification_of(&self, answer: Answer) -> Verification {
        let own = self.mode == Mode::LocalFullNode;
        match answer {
            Answer::Tip | Answer::Header => Verification::HeaderVerified,
            Answer::Filter => Verification::FilterVerified,
            Answer::Block => Verification::BlockVerified,
            Answer::Payouts => Verification::PayoutsVerified,
            Answer::Utxo if own => Verification::OwnNode,
            Answer::Utxo => Verification::InclusionProven,
            Answer::NameRecord if own => Verification::OwnNode,
            Answer::NameRecord => Verification::Name(NameLevel::CurrentSinceRecord),
            Answer::FeeEstimate | Answer::Index | Answer::NodeState if own => Verification::OwnNode,
            Answer::FeeEstimate | Answer::Index | Answer::NodeState => Verification::Claim,
        }
    }

    /// Asks every usable node for its tip, downloads and verifies the
    /// headers that are new, and moves to the chain with the most verified
    /// work. Returns the verified tip and what each node contributed.
    ///
    /// An error is returned only when the chain thread is gone. A run in
    /// which no node answered returns the unchanged chain; look at
    /// [`SyncStatus::usable`] and the nodes' outcomes.
    pub fn refresh(&self) -> Result<SyncStatus> {
        self.run(|e| e.refresh())
    }

    /// The verified chain and the nodes as of the last refresh, without
    /// asking anyone.
    pub fn status(&self) -> Result<SyncStatus> {
        self.run(|e| e.status(e.changed_last))
    }

    /// [`NodeSource::refresh`], then [`qubiqoin_wallet_core::Wallet::sync`].
    pub fn sync_wallet(
        &self,
        wallet: &mut qubiqoin_wallet_core::Wallet,
    ) -> core::result::Result<
        (SyncStatus, qubiqoin_wallet_core::scan::SyncReport),
        qubiqoin_wallet_core::WalletError,
    > {
        let status = self
            .refresh()
            .map_err(|e| qubiqoin_wallet_core::WalletError::Source(e.to_string()))?;
        let report = wallet.sync(self)?;
        Ok((status, report))
    }

    /// Height and hash of the verified tip.
    pub fn verified_tip(&self) -> Result<ChainTip> {
        self.run(|e| e.tip())
    }

    /// The verified header at `height`.
    pub fn verified_header(&self, height: u64) -> Result<Option<BlockHeader>> {
        self.run(move |e| e.header(height))
    }

    /// Whether the block `hash` is the verified block at `height`.
    pub fn is_on_chain(&self, height: u64, hash: &Hash32) -> Result<bool> {
        let hash = *hash;
        self.run(move |e| e.light.chain().contains(height, &hash))
    }

    /// Confirmations of the block at `height`, counted from the verified
    /// tip and never from a height a node names. `None` for a height that
    /// is not verified.
    pub fn confirmations(&self, height: u64) -> Result<Option<u64>> {
        self.run(move |e| e.light.chain().confirmations(height))
    }

    /// The unspent output at `outpoint` with the level it was verified to.
    ///
    /// In [`Mode::RemoteLight`] the output is proven to be created in a
    /// verified block (its transaction hashes to the outpoint's id and is
    /// in the block, or it is in the block's committed payout list); every
    /// usable node is asked whether it is unspent, and if they disagree the
    /// call fails. That it is unspent stays their statement.
    pub fn utxo_verified(&self, outpoint: &OutPoint) -> Result<Verified<Option<Utxo>>> {
        let outpoint = *outpoint;
        self.run(move |e| e.utxo(&outpoint))?
    }

    /// The record of `name` (without `.q`) with the level it was verified
    /// to.
    pub fn name_record_verified(&self, name: &[u8]) -> Result<Verified<Option<NameInfo>>> {
        let name = name.to_vec();
        self.run(move |e| e.name_record(&name))?
    }

    /// The state of `name` (without `.q`) for the next block, and the
    /// commitment a payment to it goes to while it is active.
    pub fn resolve_name(&self, name: &[u8]) -> Result<ResolvedName> {
        if !qubiqoin_core::names::is_valid_name(name) {
            return Err(ClientError::Config("malformed name".into()));
        }
        let name = name.to_vec();
        self.run(move |e| e.resolve_name(&name))?
    }

    /// What the first usable node says about itself. A claim.
    pub fn node_info(&self) -> Result<NodeInfo> {
        self.run(|e| e.first("node information", |c| c.info()))?
    }

    /// What the first usable node says about a transaction (mempool or
    /// chain). A claim.
    pub fn tx_info(&self, txid: &Hash32) -> Result<Option<TxInfo>> {
        let txid = *txid;
        self.run(move |e| e.first("the transaction", move |c| c.tx(&txid)))?
    }

    /// Whether any node knows the transaction `txid`, in its pool or in a
    /// block: what a wallet asks before it lets go of a transaction it
    /// broadcast.
    ///
    /// * `Ok(Some)`: a node knows it.
    /// * `Ok(None)`: every usable node answered, and none knows it.
    /// * `Err`: none knows it and at least one could not be asked; nothing
    ///   can be concluded, and nothing must be released.
    ///
    /// ([`NodeSource::tx_info`] stops at the first node that answers.)
    pub fn tx_seen(&self, txid: &Hash32) -> Result<Option<TxInfo>> {
        let txid = *txid;
        self.run(move |e| e.tx_seen(&txid))?
    }

    /// The transaction with this id, from the mempool or the chain of a
    /// node. The bytes are accepted only if they hash to `txid`; where the
    /// transaction is, is not proven by this call.
    pub fn transaction(&self, txid: &Hash32) -> Result<Option<Transaction>> {
        let txid = *txid;
        self.run(move |e| e.transaction(&txid))?
    }

    /// The reward payouts of the verified block at `height` with their
    /// outpoints, checked against the header's `payout_digest`.
    pub fn payouts_verified(&self, height: u64) -> Result<Option<Vec<(OutPoint, Payout)>>> {
        self.run(move |e| e.payouts(height))?
    }

    /// The block at `height`, checked against its verified header.
    pub fn block_verified(&self, height: u64) -> Result<Option<Block>> {
        self.run(move |e| e.block(height))?
    }

    /// A REST client for every node that has not been dropped, for the
    /// routes a wallet shows without verification (mining account,
    /// mempool).
    pub fn clients(&self) -> Result<Vec<NodeClient>> {
        self.run(|e| {
            e.usable()
                .into_iter()
                .filter_map(|i| e.nodes.get(i).map(|n| n.client.clone()))
                .collect()
        })
    }
}

impl Drop for NodeSource {
    fn drop(&mut self) {
        // Closing the channel ends the worker's loop.
        if let Ok(mut jobs) = self.jobs.lock() {
            let (closed, _) = mpsc::channel::<Job>();
            *jobs = closed;
        }
        if let Ok(mut worker) = self.worker.lock()
            && let Some(handle) = worker.take()
        {
            let _ = handle.join();
        }
    }
}

fn source<T>(r: Result<Result<T>>) -> SourceResult<T> {
    match r {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) | Err(e) => Err(e.into()),
    }
}

impl ChainSource for NodeSource {
    /// The verified tip as of the last [`NodeSource::refresh`]. No node is
    /// asked.
    fn tip(&self) -> SourceResult<ChainTip> {
        self.verified_tip().map_err(Into::into)
    }

    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        self.verified_header(height).map_err(Into::into)
    }

    fn headers(&self, from: u64, count: u32) -> SourceResult<Vec<BlockHeader>> {
        self.run(move |e| e.headers(from, count))
            .map_err(Into::into)
    }

    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        source(self.run(move |e| e.filter(height)))
    }

    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        source(self.run(move |e| e.block(height)))
    }

    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>> {
        source(self.run(move |e| e.payouts(height)))
            .map(|p| p.map(|list| list.into_iter().map(|(_, payout)| payout).collect()))
    }

    fn utxo(&self, outpoint: &OutPoint) -> SourceResult<Option<Utxo>> {
        self.utxo_verified(outpoint)
            .map(|v| v.value)
            .map_err(Into::into)
    }

    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        let tx = tx.clone();
        source(self.run(move |e| e.submit(&tx)))
    }

    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        source(self.run(|e| e.fee_estimate()))
    }

    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>> {
        self.name_record_verified(name)
            .map(|v| v.value)
            .map_err(Into::into)
    }

    fn name_history(&self, name: &[u8], limit: usize) -> SourceResult<Option<Vec<NameEvent>>> {
        let name = name.to_vec();
        source(self.run(move |e| e.name_history(&name, limit)))
    }

    fn address_utxos(
        &self,
        _ack: PrivacyReducing,
        commitment: &Hash32,
    ) -> SourceResult<Option<Vec<(OutPoint, Utxo)>>> {
        let commitment = *commitment;
        source(self.run(move |e| e.address_utxos(&commitment)))
    }

    fn address_history(
        &self,
        _ack: PrivacyReducing,
        commitment: &Hash32,
    ) -> SourceResult<Option<Vec<(Hash32, u64)>>> {
        let commitment = *commitment;
        source(self.run(move |e| e.address_history(&commitment)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_send_sync<T: Send + Sync>() {}

    #[test]
    fn the_source_can_be_shared_between_threads() {
        is_send_sync::<NodeSource>();
        is_send_sync::<NodeClient>();
    }

    #[test]
    fn the_local_mode_is_only_for_one_node_on_this_computer() {
        let one = |u: &str| vec![u.to_string()];
        assert!(NodeSource::local(Network::Devnet, "http://127.0.0.1:9").is_ok());
        assert!(NodeSource::local(Network::Devnet, "http://localhost:9").is_ok());
        let e = NodeSource::local(Network::Devnet, "http://node.example.org").unwrap_err();
        assert!(matches!(e, ClientError::Config(_)), "{e}");
        let e = NodeSource::new(
            Network::Devnet,
            &["http://127.0.0.1:9".into(), "http://127.0.0.1:10".into()],
            Mode::LocalFullNode,
            NodeSourceOptions::default(),
        )
        .unwrap_err();
        assert!(matches!(e, ClientError::Config(_)), "{e}");
        assert!(NodeSource::remote(Network::Devnet, &one("http://node.example.org")).is_ok());
        assert!(NodeSource::remote(Network::Devnet, &[]).is_err());
        assert!(
            NodeSource::remote(
                Network::Devnet,
                &["http://127.0.0.1:9".into(), "http://127.0.0.1:9/".into()]
            )
            .is_err()
        );
    }

    #[test]
    fn a_new_source_holds_only_the_genesis_block() {
        let s = NodeSource::remote(Network::Devnet, &["http://127.0.0.1:9".to_string()]).unwrap();
        let params = Network::Devnet.params();
        let tip = s.verified_tip().unwrap();
        assert_eq!((tip.height, tip.hash), (0, params.genesis_hash()));
        assert_eq!(ChainSource::tip(&s).unwrap(), tip);
        assert!(ChainSource::header(&s, 1).unwrap().is_none());
        assert_eq!(s.confirmations(0).unwrap(), Some(1));
        assert_eq!(s.confirmations(1).unwrap(), None);
        // The genesis block has no payouts and needs no node to say so.
        assert_eq!(ChainSource::payouts(&s, 0).unwrap(), Some(vec![]));
        // Nothing listens on that port: the node is unavailable, not dropped.
        let status = s.refresh().unwrap();
        assert_eq!(status.tip, tip);
        assert_eq!(status.usable, 1);
        assert!(matches!(status.nodes[0].last, NodeOutcome::Unavailable(_)));
    }

    #[test]
    fn a_partial_header_download_is_progress_without_tip_agreement() {
        let mut engine = Engine::new(
            Network::Devnet,
            Mode::RemoteLight,
            vec![
                NodeClient::new("http://127.0.0.1:9").unwrap(),
                NodeClient::new("http://127.0.0.1:10").unwrap(),
            ],
            &NodeSourceOptions::default(),
        )
        .unwrap();
        let tip = engine.tip();
        let exact = Some((tip.height, tip.hash));
        engine.nodes[0].last = NodeOutcome::Adopted { headers: 1 };
        engine.nodes[1].last = NodeOutcome::Agrees;
        engine.nodes[1].link.last_tip.set(exact);
        for advertised in [
            None,
            Some((tip.height + 1, tip.hash)),
            Some((tip.height, [7; 32])),
        ] {
            engine.nodes[0].link.last_tip.set(advertised);
            let status = engine.status(true);
            assert!(status.changed);
            assert_eq!(status.tip, tip);
            assert_eq!(status.agreeing, 1);
            assert_eq!(status.usable, 2);
            assert!(matches!(status.nodes[0].last, NodeOutcome::Unavailable(_)));
            assert_eq!(status.nodes[1].last, NodeOutcome::Agrees);
        }
        engine.nodes[1].last = NodeOutcome::Unavailable("offline".into());
        assert_eq!(engine.status(false).agreeing, 0);
        engine.nodes[0].link.last_tip.set(exact);
        let complete = engine.status(true);
        assert_eq!(complete.agreeing, 1);
        assert_eq!(complete.nodes[0].last, NodeOutcome::Adopted { headers: 1 });
    }

    #[test]
    fn levels_by_mode() {
        let local = NodeSource::local(Network::Devnet, "http://127.0.0.1:9").unwrap();
        let remote = NodeSource::remote(Network::Devnet, &["http://127.0.0.1:9".into()]).unwrap();
        assert_eq!(local.mode(), Mode::LocalFullNode);
        assert_eq!(remote.mode(), Mode::RemoteLight);
        for s in [&local, &remote] {
            assert_eq!(
                s.verification_of(Answer::Header),
                Verification::HeaderVerified
            );
            assert_eq!(
                s.verification_of(Answer::Filter),
                Verification::FilterVerified
            );
            assert_eq!(
                s.verification_of(Answer::Block),
                Verification::BlockVerified
            );
            assert_eq!(
                s.verification_of(Answer::Payouts),
                Verification::PayoutsVerified
            );
        }
        assert_eq!(local.verification_of(Answer::Utxo), Verification::OwnNode);
        assert_eq!(
            remote.verification_of(Answer::Utxo),
            Verification::InclusionProven
        );
        assert_eq!(
            remote.verification_of(Answer::FeeEstimate),
            Verification::Claim
        );
        assert_eq!(
            remote.verification_of(Answer::NameRecord),
            Verification::Name(NameLevel::CurrentSinceRecord)
        );
    }
}
