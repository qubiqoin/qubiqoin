//! Read-only local V3 evidence. Transaction ids in tickets are search keys.
//! A validated block and the current chain state must agree on each one.
use super::*;
use bitcoin::{Block, BlockHash};
use qubiqoin_swap::v3::{Agreement, NetworkPair, Prelock, Trade, View};
use qubiqoin_wallet_core::descriptor;
use std::collections::{BTreeMap, BTreeSet};

const PAIR: NetworkPair = NetworkPair::DevnetRegtest;
const MAX_AGE: Duration = Duration::from_secs(60);
const MAX_BLOCKS: u64 = 4096;
const MAX_POOL: usize = 512;
const MAX_MATCHES: usize = 8;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_FILTERS: u64 = 16_384;

struct Native {
    tip: ChainTip,
    mtp: u64,
    pre: OutPoint,
    hold: Q,
    sixth: u64,
    sale: Option<(OutPoint, Q)>,
}

pub(crate) struct Snapshot {
    started: Instant,
    native: Option<Native>,
    point: Option<OutPoint>,
    bitcoin: BtcTip,
    expected: Option<BtcOutput>,
    deposits: BTreeMap<BtcPoint, B>,
}

impl Snapshot {
    fn fresh(&self) -> SwapResult<()> {
        if self.started.elapsed() > MAX_AGE {
            return Err(Error::State("V3 observation expired. Refresh both nodes"));
        }
        Ok(())
    }
    fn native(&self) -> SwapResult<&Native> {
        self.fresh()?;
        self.native
            .as_ref()
            .ok_or(Error::State("QBQ was not checked"))
    }
    /// Only a confirmed rollover, never an inferred or pending one.
    pub(crate) fn rollover(&self) -> Option<OutPoint> {
        self.native().ok()?.sale.as_ref().map(|p| p.0)
    }
    /// Includes pending and already spent Bitcoin deposits. An ambiguous
    /// history cannot select a single sale. Check depth via Trade::legs.
    pub(crate) fn deposits(&self) -> Result<Option<Deposits>> {
        self.fresh()?;
        ensure!(
            self.deposits.len() <= 1,
            "Multiple Bitcoin deposits match this swap"
        );
        let Some((point, _)) = self.deposits.first_key_value() else {
            return Ok(None);
        };
        let qbq = self.point.context("Missing V3 rollover")?;
        Ok(Some(Deposits {
            qbq_txid: hex::encode(qbq.txid),
            qbq_index: qbq.index,
            btc_txid: point.txid.to_string(),
            btc_index: point.vout,
        }))
    }
}

impl ChainView for Snapshot {
    fn now(&self) -> u64 {
        now()
    }
    fn qbq_mtp(&self) -> SwapResult<u64> {
        Ok(self.native()?.mtp)
    }
    fn btc_mtp(&self) -> SwapResult<u64> {
        self.fresh()?;
        Ok(self.bitcoin.mtp)
    }
    fn qbq(&self, outpoint: OutPoint) -> SwapResult<Q> {
        let n = self.native()?;
        if n.pre == outpoint {
            return Ok(n.hold.clone());
        }
        n.sale
            .as_ref()
            .filter(|p| p.0 == outpoint)
            .map(|p| p.1.clone())
            .ok_or(Error::State("QBQ output was not checked"))
    }
    fn btc(&self, outpoint: BtcPoint) -> SwapResult<B> {
        self.fresh()?;
        self.deposits
            .get(&outpoint)
            .cloned()
            .ok_or(Error::State("Bitcoin output was not checked"))
    }
}

impl View for Snapshot {
    fn qbq_genesis(&self) -> SwapResult<Hash32> {
        self.native()?;
        Ok(PAIR.qbq_genesis())
    }
    fn btc_genesis(&self) -> SwapResult<BlockHash> {
        self.fresh()?;
        Ok(PAIR.btc_genesis())
    }
    fn qbq_height(&self) -> SwapResult<u64> {
        Ok(self.native()?.tip.height)
    }
    fn prelock_sixth_mtp(&self, point: OutPoint) -> SwapResult<u64> {
        let n = self.native()?;
        if n.pre != point {
            return Err(Error::State("Unknown V3 prelock"));
        }
        Ok(n.sixth)
    }
    fn bitcoin_deposits(&self, expected: &BtcOutput) -> SwapResult<Vec<BtcPoint>> {
        self.fresh()?;
        if self.expected.as_ref() != Some(expected) {
            return Err(Error::State(
                "Bitcoin history was not checked for this output",
            ));
        }
        Ok(self.deposits.keys().copied().collect())
    }
}

fn at_height(source: &impl ChainSource, height: u64) -> Result<u64> {
    let header = source
        .header(height)?
        .context("Missing verified QBQ header")?;
    ensure!(header.height == height, "Wrong QBQ header");
    qbq_time(
        source,
        ChainTip {
            height,
            hash: header.hash(),
        },
    )
}

/// The compact filters include the commitment of each input's spent
/// output. Full DNA nodes without the archive spender index can therefore
/// still locate a sale spend. Only a verified body proves the spend.
fn discover(
    source: &impl ChainSource,
    tip: ChainTip,
    from: u64,
    point: OutPoint,
    commitment: &Hash32,
    started: Instant,
) -> Result<Transaction> {
    for height in (from..=tip.height).take(MAX_FILTERS as usize) {
        ensure!(started.elapsed() < MAX_AGE, "QBQ spend search timed out");
        let header = source.header(height)?.context("Missing QBQ header")?;
        let filter = source.filter(height)?.context("Missing QBQ filter")?;
        ensure!(
            header.height == height
                && qubiqoin_core::filter::filter_hash(&filter) == header.filter_hash,
            "Mismatched QBQ compact filter"
        );
        if qubiqoin_core::filter::filter_matches(&filter, &header.prev, height, commitment)? {
            let block = source.block(height)?.context("Missing QBQ block")?;
            ensure!(
                block.hash() == header.hash()
                    && qubiqoin_core::types::tx_root(&block.txs) == header.tx_root
                    && qubiqoin_core::types::witness_root(&block.txs) == header.witness_root,
                "Changed QBQ block or witness"
            );
            if let Some(tx) = block.txs.into_iter().find(|t| t.inputs.contains(&point)) {
                ensure!(
                    tip == source.tip()?,
                    "QBQ tip changed during spend discovery"
                );
                return Ok(tx);
            }
        }
    }
    anyhow::bail!("Could not find the QBQ spend in verified blocks. Check an archive DNA")
}

fn native_output(
    source: &NodeSource,
    tip: ChainTip,
    point: OutPoint,
    expected: TxOut,
    rollover: Option<OutPoint>,
    started: Instant,
) -> Result<(Q, u64)> {
    let (tx, depth, hint, _) = qbq_tx(source, tip, point.txid)?;
    let height = tip.height - (u64::from(depth) - 1);
    ensure!(
        tx.outputs.get(point.index as usize) == Some(&expected),
        "Wrong V3 deposit or amount"
    );
    let row = &hint["outputs"][point.index as usize];
    ensure!(row["index"] == point.index, "Missing QBQ output index");
    let by = row.get("spent_by").context("Missing QBQ spender state")?;
    let coin = source.utxo(&point)?;
    if let Some(coin) = coin {
        ensure!(
            row["spent"] == false && by.is_null(),
            "Pending or conflicting QBQ spend"
        );
        ensure!(
            !coin.reward && coin.height == height && coin.output == expected,
            "QBQ output differs from verified block"
        );
        return Ok((
            Observation::Unspent {
                output: expected,
                confirmations: depth,
            },
            height,
        ));
    }
    ensure!(row["spent"] == true, "Missing QBQ output");
    let id = if let Some(p) = rollover {
        // The exact rollover txid is known even without a spender index.
        ensure!(
            by.is_null() || *by == hex::encode(p.txid),
            "Prelock spent outside this trade"
        );
        p.txid
    } else if by.is_null() {
        discover(
            source,
            tip,
            height,
            point,
            expected.commitment().context("Missing QBQ policy")?,
            started,
        )?
        .txid()
    } else {
        by.as_str()
            .and_then(parse_hash)
            .context("Invalid QBQ spender id")?
    };
    let (spend, confirmations, _, _) = qbq_tx(source, tip, id)?;
    ensure!(
        confirmations <= depth && spend.inputs.contains(&point),
        "Unrelated QBQ spender"
    );
    Ok((
        Observation::Spent {
            output: expected,
            spend,
            confirmations,
        },
        height,
    ))
}

fn pay(descriptor: &str, value: u64) -> Result<TxOut> {
    let (network, descriptor) = descriptor::parse(descriptor)?;
    ensure!(network == PAIR.qbq(), "Wrong QBQ descriptor network");
    Ok(TxOut::Pay {
        value,
        commitment: descriptor.policy()?.commitment(),
    })
}

fn native(
    source: &NodeSource,
    terms: &Agreement,
    trade: &Trade,
    started: Instant,
) -> Result<Native> {
    ensure!(
        source.mode() == Mode::LocalFullNode,
        "V3 requires a local full DNA"
    );
    let tip = source.refresh()?.tip;
    check_dna(source, tip)?;
    ensure!(
        source
            .header(0)?
            .is_some_and(|h| h.hash() == PAIR.qbq_genesis()),
        "Wrong QBQ genesis"
    );
    let pre = OutPoint {
        txid: parse_hash(&terms.prelock_txid).context("Invalid prelock")?,
        index: terms.prelock_index,
    };
    let lock = Prelock::for_pair(PAIR, &terms.listing)?;
    let point = trade.expected_rollover();
    let (hold, height) = native_output(
        source,
        tip,
        pre,
        pay(&lock.descriptor(), terms.listing.gross_qubits)?,
        Some(point),
        started,
    )?;
    let sixth = height
        .checked_add(5)
        .filter(|h| *h <= tip.height)
        .context("Wait for six prelock confirmations")?;
    let sixth = at_height(source, sixth)?;
    ensure!(
        sixth <= terms.listing.start,
        "Prelock missed the listing deadline"
    );
    let sale = if let Observation::Spent { confirmations, .. } = &hold {
        let (output, height) = native_output(
            source,
            tip,
            point,
            pay(&trade.descriptor(), terms.swap.qbq_qubits)?,
            None,
            started,
        )?;
        ensure!(
            height == tip.height - (u64::from(*confirmations) - 1)
                && height > 0
                && at_height(source, height - 1)? >= lock.maturity(),
            "Wrong rollover height or immature prelock"
        );
        Some((point, output))
    } else {
        None
    };
    Ok(Native {
        tip,
        mtp: qbq_time(source, tip)?,
        pre,
        hold,
        sixth,
        sale,
    })
}

fn raw(value: &Value, budget: &mut usize) -> Result<Vec<u8>> {
    let text = value.as_str().context("Missing raw Core data")?;
    ensure!(
        !text.is_empty() && text.len() <= 8_000_000 && text.len().is_multiple_of(2),
        "Invalid Core data length"
    );
    *budget = budget
        .checked_sub(text.len() / 2)
        .context("Regtest data exceeds V3 scan limit")?;
    Ok(hex::decode(text)?)
}

fn pool(value: &Value) -> Result<(u64, BTreeSet<Txid>)> {
    let sequence = value["mempool_sequence"]
        .as_u64()
        .context("Missing Bitcoin pool sequence")?;
    let list = value["txids"].as_array().context("Missing Bitcoin pool")?;
    ensure!(
        list.len() <= MAX_POOL,
        "Regtest mempool exceeds V3 scan limit"
    );
    let mut ids = BTreeSet::new();
    for v in list {
        let id: Txid = v.as_str().context("Invalid Bitcoin pool id")?.parse()?;
        ensure!(ids.insert(id), "Duplicate Bitcoin pool id");
    }
    Ok((sequence, ids))
}

fn record(
    map: &mut BTreeMap<BtcPoint, B>,
    expected: &BtcOutput,
    txs: &[BtcTx],
    depth: u32,
) -> Result<()> {
    // A mempool response need not be in topological order.
    for tx in txs {
        for (index, output) in tx.output.iter().enumerate().filter(|(_, o)| *o == expected) {
            ensure!(!tx.is_coinbase(), "Coinbase is not a valid V3 deposit");
            ensure!(map.len() < MAX_MATCHES, "Too many matching V3 deposits");
            let out = BtcPoint::new(tx.compute_txid(), u32::try_from(index)?);
            ensure!(
                map.insert(
                    out,
                    Observation::Unspent {
                        output: output.clone(),
                        confirmations: depth
                    }
                )
                .is_none(),
                "Duplicate Bitcoin funding outpoint"
            );
        }
    }
    for tx in txs {
        for input in &tx.input {
            let Some(o) = map.get_mut(&input.previous_output) else {
                continue;
            };
            ensure!(
                matches!(o, Observation::Unspent { .. }),
                "Conflicting Bitcoin spends"
            );
            *o = Observation::Spent {
                output: expected.clone(),
                spend: tx.clone(),
                confirmations: depth,
            };
        }
    }
    Ok(())
}

fn check_utxo(utxo: &Value, tip: &BtcTip, observation: &B) -> Result<()> {
    match observation {
        Observation::Unspent {
            output,
            confirmations,
        } => {
            ensure!(
                utxo["bestblock"] == tip.hash.to_string()
                    && utxo["confirmations"] == *confirmations
                    && utxo["coinbase"] == false
                    && utxo["scriptPubKey"]["hex"] == hex::encode(output.script_pubkey.as_bytes()),
                "Bitcoin UTXO disagrees with the scan"
            );
        }
        Observation::Spent { .. } => ensure!(utxo.is_null(), "Spent Bitcoin output still present"),
        Observation::Missing => anyhow::bail!("Unknown Bitcoin output"),
    }
    Ok(())
}

/// Core validates consensus. Additionally check the raw history back to
/// regtest genesis, including each header link and both witness and txid
/// commitments. All limits are fail-closed. Never truncate the search.
fn history(
    core: &Core,
    tip: &BtcTip,
    expected: &BtcOutput,
    started: Instant,
) -> Result<BTreeMap<BtcPoint, B>> {
    ensure!(
        tip.height <= MAX_BLOCKS,
        "Regtest history exceeds V3 block limit"
    );
    let mut budget = MAX_BYTES;
    let mut deposits = BTreeMap::new();
    let mut prev = None;
    let mut times = Vec::new();
    let target = bitcoin::blockdata::constants::genesis_block(PAIR.bitcoin())
        .header
        .target();
    for h in 0..=tip.height {
        ensure!(started.elapsed() < MAX_AGE, "Regtest block scan timed out");
        let hash: BlockHash = core
            .rpc("getblockhash", json!([h]))?
            .as_str()
            .context("Missing Bitcoin block hash")?
            .parse()?;
        let data = core.rpc("getblock", json!([hash.to_string(), 0]))?;
        let block: Block = bitcoin::consensus::deserialize(&raw(&data, &mut budget)?)?;
        ensure!(
            block.header.validate_pow(target)? == hash
                && prev.map_or(hash == PAIR.btc_genesis(), |p| p
                    == block.header.prev_blockhash)
                && block.txdata.first().is_some_and(BtcTx::is_coinbase)
                && block.check_merkle_root()
                && block.check_witness_commitment(),
            "Invalid Bitcoin block, witness or chain"
        );
        if h + 11 > tip.height {
            times.push(u64::from(block.header.time));
        }
        record(
            &mut deposits,
            expected,
            &block.txdata,
            u32::try_from(tip.height - h + 1)?,
        )?;
        prev = Some(hash);
    }
    times.sort_unstable();
    ensure!(
        prev == Some(tip.hash) && times[times.len() / 2] == tip.mtp,
        "Regtest tip or median time changed"
    );
    let initial = pool(&core.rpc("getrawmempool", json!([false, true]))?)?;
    let mut pending = Vec::new();
    for id in &initial.1 {
        ensure!(
            started.elapsed() < MAX_AGE,
            "Bitcoin mempool scan timed out"
        );
        let data = core.rpc("getrawtransaction", json!([id.to_string(), false]))?;
        let tx: BtcTx = bitcoin::consensus::deserialize(&raw(&data, &mut budget)?)?;
        ensure!(
            tx.compute_txid() == *id && !tx.is_coinbase(),
            "Invalid Bitcoin mempool transaction"
        );
        pending.push(tx);
    }
    record(&mut deposits, expected, &pending, 0)?;
    for (point, status) in &deposits {
        let coin = core.rpc(
            "gettxout",
            json!([point.txid.to_string(), point.vout, true]),
        )?;
        check_utxo(&coin, tip, status)?;
    }
    ensure!(
        initial == pool(&core.rpc("getrawmempool", json!([false, true]))?)?,
        "Bitcoin mempool changed. Refresh the swap"
    );
    Ok(deposits)
}

fn capture(
    core: &Core,
    trade: &Trade,
    point: Option<OutPoint>,
    native: Option<Native>,
    started: Instant,
) -> Result<Snapshot> {
    let bitcoin = BtcTip::read(core)?;
    ensure!(
        core.rpc("getblockhash", json!([0]))? == PAIR.btc_genesis().to_string(),
        "Incorrect regtest genesis"
    );
    let expected = point.map(|p| trade.observation_output(p)).transpose()?;
    let deposits = match &expected {
        Some(o) => history(core, &bitcoin, o, started)?,
        None => BTreeMap::new(),
    };
    ensure!(
        bitcoin == BtcTip::read(core)?,
        "Bitcoin chain changed. Refresh the swap"
    );
    let view = Snapshot {
        started,
        native,
        point,
        bitcoin,
        expected,
        deposits,
    };
    view.fresh()?;
    Ok(view)
}

pub(crate) fn observe(app: &App, core: &Core, agreement: &Agreement) -> Result<Snapshot> {
    ensure!(app.network == PAIR.qbq(), "V3 requires QBQ devnet");
    let trade = Trade::for_pair(PAIR, agreement)?;
    let source = app.source().map_err(|e| anyhow!(e))?;
    let started = Instant::now();
    let native = native(&source, agreement, &trade, started)?;
    let tip = native.tip;
    let point = native.sale.as_ref().map(|s| s.0);
    let view = capture(core, &trade, point, Some(native), started)?;
    check_dna(&source, tip)?;
    // Also check unconfirmed QBQ conflicts that arrived during the BTC scan.
    let unspent = if let Some(p) = point {
        matches!(view.qbq(p)?, Observation::Unspent { .. }).then_some(p)
    } else {
        Some(view.native()?.pre)
    };
    if let Some(p) = unspent {
        let (current, _) = qbq_output(&source, tip, p, None)?;
        ensure!(
            matches!(current, Observation::Unspent { .. }),
            "Changed QBQ output"
        );
    }
    check_dna(&source, tip)?;
    view.fresh()?;
    Ok(view)
}

/// A buyer may need a refund while the native node is offline. Never
/// authorize a QBQ action with this snapshot.
pub(crate) fn bitcoin_only(
    core: &Core,
    agreement: &Agreement,
    point: OutPoint,
) -> Result<Snapshot> {
    let trade = Trade::for_pair(PAIR, agreement)?;
    capture(core, &trade, Some(point), None, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plans::common;

    #[test]
    fn native_filter_spend_discovery_checks_witness_and_tip() {
        let node = common::base().node.fork();
        let mut w = common::synced(0, &node);
        let plan = w
            .plan_payment(&[([44; 32], common::COIN)], common::RATE)
            .unwrap();
        let input = plan.psqt.tx.inputs[0];
        let id = *plan.psqt.inputs[0].spent.commitment().unwrap();
        common::run(&mut w, plan, &node);
        let block = node.mine(common::base().miners[0]);
        let h = block.header.height;
        node.mine_n(common::base().miners[1], 5);
        let tip = node.tip().unwrap();
        assert_eq!(at_height(&node, h + 5).unwrap(), node.chain().mtp());
        assert!(at_height(&node, h + 6).is_err());
        let find = || discover(&node, tip, h - 1, input, &id, Instant::now());
        assert_eq!(find().unwrap(), block.txs[0]);
        let mut wrong = block.clone();
        wrong.txs[0].witnesses.clear();
        node.set_tamper(common::Tamper {
            block: Some((h, wrong)),
            ..Default::default()
        });
        assert!(find().is_err());
        node.set_tamper(common::Tamper {
            filter: Some((h, vec![])),
            ..Default::default()
        });
        assert!(find().is_err());
        node.set_tamper(common::Tamper::default());
        node.undo(1);
        assert!(find().is_err());
    }

    #[test]
    fn incomplete_history_and_expired_snapshots_are_unusable() {
        let id = "01".repeat(32);
        assert!(pool(&json!({"txids":[]})).is_err());
        assert!(pool(&json!({"txids":[id,id],"mempool_sequence":1})).is_err());
        assert!(pool(&json!({"txids":vec![id;MAX_POOL+1],"mempool_sequence":1})).is_err());
        let mut budget = 1;
        assert!(raw(&json!("abcd"), &mut budget).is_err());
        assert!(raw(&json!("b"), &mut budget).is_err());
        let tip = BtcTip {
            height: 1,
            hash: PAIR.btc_genesis(),
            mtp: now(),
        };
        let output = BtcOutput {
            value: bitcoin::Amount::ONE_SAT,
            script_pubkey: bitcoin::ScriptBuf::new(),
        };
        let mut view = Snapshot {
            started: Instant::now(),
            native: None,
            point: None,
            bitcoin: tip,
            expected: None,
            deposits: BTreeMap::new(),
        };
        assert!(view.bitcoin_deposits(&output).is_err());
        assert!(view.btc(BtcPoint::null()).is_err());
        assert!(view.qbq_mtp().is_err());
        view.expected = Some(output.clone());
        assert!(view.bitcoin_deposits(&output).unwrap().is_empty());
        view.started -= MAX_AGE;
        assert!(view.bitcoin_deposits(&output).is_err());
        assert!(view.btc_mtp().is_err());
        assert!(view.deposits().is_err());
    }
}
