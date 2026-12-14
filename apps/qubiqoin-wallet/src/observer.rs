//! Short-lived observations from our two local nodes. An order book gives
//! us outpoints and optional spending txids. It never supplies transactions,
//! confirmations, clock values, spent flags or trusted state.
pub(crate) mod v3;

use crate::app::App;
use crate::chain::{Mode, NodeSource, parse_hash};
use crate::echange::Core;
use anyhow::{Context, Result, anyhow, ensure};
use qubiqoin_core::consensus::median_time_past;
use qubiqoin_core::params::MEDIAN_TIME_WINDOW;
use qubiqoin_core::{Hash32, Network, OutPoint, Transaction, TxOut, now};
use qubiqoin_swap::bitcoin::{
    self, OutPoint as BtcPoint, Transaction as BtcTx, TxOut as BtcOutput, Txid,
};
use qubiqoin_swap::{
    ChainView, Contract, Deposits, Error, Observation, Result as SwapResult, Terms,
};
use qubiqoin_wallet_core::{ChainSource, ChainTip};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

type Q = Observation<TxOut, Transaction>;
type B = Observation<BtcOutput, BtcTx>;

pub(crate) struct Snapshot {
    started: Instant,
    qtime: u64,
    btime: u64,
    qbq: (OutPoint, Q),
    btc: Option<(BtcPoint, B)>,
    /// Timestamp of the verified final QBQ leg. A late refresh or ticket
    /// recovery must not move an old settlement into a new price interval.
    pub(crate) qbq_spent_at: Option<u64>,
}

impl Snapshot {
    fn fresh(&self) -> SwapResult<()> {
        if self.started.elapsed() > Duration::from_secs(60) {
            return Err(Error::State(
                "chain observation expired. Refresh both nodes",
            ));
        }
        Ok(())
    }
}

impl ChainView for Snapshot {
    fn qbq_mtp(&self) -> SwapResult<u64> {
        self.fresh()?;
        Ok(self.qtime)
    }
    fn btc_mtp(&self) -> SwapResult<u64> {
        self.fresh()?;
        Ok(self.btime)
    }
    fn now(&self) -> u64 {
        now()
    }
    fn qbq(&self, outpoint: OutPoint) -> SwapResult<Q> {
        self.fresh()?;
        if self.qbq.0 != outpoint {
            return Err(Error::State("QBQ outpoint was not checked"));
        }
        Ok(self.qbq.1.clone())
    }
    fn btc(&self, outpoint: BtcPoint) -> SwapResult<B> {
        self.fresh()?;
        self.btc
            .as_ref()
            .filter(|(point, _)| *point == outpoint)
            .map(|(_, v)| v.clone())
            .ok_or(Error::State("Bitcoin outpoint was not checked"))
    }
}

/// The local DNA's index locates a candidate block. Only use transaction
/// data from the body checked against the wallet's verified header chain.
fn qbq_tx(
    source: &NodeSource,
    tip: ChainTip,
    id: Hash32,
) -> Result<(Transaction, u32, Value, u64)> {
    let hint = source.get_json(&format!("/v1/tx/{}", hex::encode(id)))?;
    ensure!(
        hint["in_main_chain"] == true && hint["status"] == "confirmed",
        "QBQ transaction is not confirmed"
    );
    let height = hint["height"]
        .as_u64()
        .context("Missing QBQ block height")?;
    ensure!(
        height > 0 && height <= tip.height,
        "QBQ block outside the verified chain"
    );
    let block = source
        .block(height)?
        .context("QBQ block unavailable. Check your full DNA")?;
    ensure!(
        hint["block"] == hex::encode(block.hash()) && block.header.height == height,
        "QBQ chain changed during verification"
    );
    let tx = block
        .txs
        .into_iter()
        .find(|tx| tx.txid() == id)
        .context("QBQ transaction missing from verified block")?;
    ensure!(
        hint["wtxid"] == hex::encode(tx.wtxid()),
        "QBQ transaction witness does not match"
    );
    Ok((
        tx,
        u32::try_from(tip.height - height + 1)?,
        hint,
        block.header.timestamp,
    ))
}

fn qbq_output(
    source: &NodeSource,
    tip: ChainTip,
    point: OutPoint,
    spent_by: Option<Hash32>,
) -> Result<(Q, Option<u64>)> {
    let (tx, depth, hint, _) = qbq_tx(source, tip, point.txid)?;
    let output = tx
        .outputs
        .get(point.index as usize)
        .context("Missing QBQ output")?
        .clone();
    let index = &hint["outputs"][point.index as usize];
    ensure!(index["index"] == point.index, "Missing QBQ output status");
    let utxo = source.utxo(&point)?;
    if let Some(id) = spent_by {
        ensure!(
            utxo.is_none() && index["spent"] == true,
            "The QBQ output is still unspent"
        );
        let (spend, confirmations, _, time) = qbq_tx(source, tip, id)?;
        ensure!(
            confirmations <= depth && spend.inputs.contains(&point),
            "QBQ transaction did not spend this output"
        );
        Ok((
            Observation::Spent {
                output,
                spend,
                confirmations,
            },
            Some(time),
        ))
    } else {
        let coin = utxo.context(
            "QBQ output unavailable. For a spent deposit, provide the confirmed spend txid",
        )?;
        ensure!(
            index["spent"] == false && index.get("spent_by").is_some_and(Value::is_null),
            "A QBQ transaction is already spending this deposit"
        );
        ensure!(
            !coin.reward
                && coin.height == tip.height + 1 - u64::from(depth)
                && coin.output == output,
            "QBQ output disagrees with the verified transaction"
        );
        Ok((
            Observation::Unspent {
                output,
                confirmations: depth,
            },
            None,
        ))
    }
}

/// Recompute MTP from the verified header cache including the tip itself.
fn qbq_time(source: &impl ChainSource, tip: ChainTip) -> Result<u64> {
    let count = (tip.height.saturating_add(1)).min(MEDIAN_TIME_WINDOW as u64);
    let headers = source.headers(tip.height - (count - 1), count as u32)?;
    ensure!(
        headers.len() == count as usize && headers.last().is_some_and(|h| h.hash() == tip.hash),
        "QBQ headers unavailable"
    );
    let history: Vec<_> = headers
        .iter()
        .map(|h| (h.timestamp, h.difficulty))
        .collect();
    Ok(median_time_past(&history))
}

fn check_dna(source: &NodeSource, tip: ChainTip) -> Result<()> {
    let info = source.info()?;
    ensure!(
        info["synced"] == true && info["network"] == "devnet",
        "Wait for a synced local devnet DNA"
    );
    ensure!(
        info["tip"] == hex::encode(tip.hash)
            && info["height"] == tip.height
            && source.tip()? == tip,
        "QBQ chain changed. Refresh the swap"
    );
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct BtcTip {
    height: u64,
    hash: bitcoin::BlockHash,
    mtp: u64,
}

impl BtcTip {
    fn from_info(info: &Value) -> Result<Self> {
        ensure!(
            info["chain"] == "regtest",
            "Exchange only supports Bitcoin Core regtest"
        );
        let height = info["blocks"].as_u64().context("Missing Bitcoin height")?;
        ensure!(
            info["initialblockdownload"] == false && info["headers"] == height,
            "Wait for Bitcoin Core to synchronize"
        );
        Ok(Self {
            height,
            hash: info["bestblockhash"]
                .as_str()
                .context("Missing Bitcoin tip")?
                .parse()?,
            mtp: info["mediantime"]
                .as_u64()
                .context("Missing Bitcoin median time")?,
        })
    }
    fn read(core: &Core) -> Result<Self> {
        Self::from_info(&core.rpc("getblockchaininfo", json!([]))?)
    }
}

/// The wallet trusts its authenticated local Bitcoin Core's validated
/// chain. Use consensus bytes for satoshis and the witness, never a
/// floating-point RPC amount. Recheck membership against the active tip.
fn btc_tx(core: &Core, tip: &BtcTip, id: Txid) -> Result<(BtcTx, u32)> {
    let data = core
        .rpc("getrawtransaction", json!([id.to_string(), 1]))
        .context("Bitcoin transaction unavailable. Check regtest and txindex")?;
    let depth = data["confirmations"]
        .as_u64()
        .context("Bitcoin transaction is not confirmed")?;
    ensure!(
        depth > 0 && depth <= tip.height,
        "Bitcoin confirmation count outside the active chain"
    );
    let block: bitcoin::BlockHash = data["blockhash"]
        .as_str()
        .context("Missing Bitcoin block")?
        .parse()?;
    let on_chain = core.rpc("getblockhash", json!([tip.height - (depth - 1)]))?;
    ensure!(
        on_chain == block.to_string(),
        "Bitcoin transaction outside the active chain"
    );
    let raw = data["hex"]
        .as_str()
        .context("Missing raw Bitcoin transaction")?;
    ensure!(raw.len() <= 8_000_000, "Bitcoin transaction too large");
    let tx: BtcTx = bitcoin::consensus::deserialize(&hex::decode(raw)?)?;
    ensure!(
        !tx.is_coinbase()
            && tx.compute_txid() == id
            && tx.compute_wtxid().to_string() == data["hash"],
        "Bitcoin transaction or witness mismatch"
    );
    Ok((tx, u32::try_from(depth)?))
}

fn btc_output(core: &Core, tip: &BtcTip, point: BtcPoint, spent_by: Option<Txid>) -> Result<B> {
    let (tx, depth) = btc_tx(core, tip, point.txid)?;
    let output = tx
        .output
        .get(point.vout as usize)
        .context("Missing Bitcoin output")?
        .clone();
    let utxo = core.rpc(
        "gettxout",
        json!([point.txid.to_string(), point.vout, true]),
    )?;
    if let Some(id) = spent_by {
        ensure!(utxo.is_null(), "Bitcoin output is still unspent");
        let (spend, confirmations) = btc_tx(core, tip, id)?;
        ensure!(
            confirmations <= depth && spend.input.iter().any(|i| i.previous_output == point),
            "Bitcoin transaction did not spend this output"
        );
        Ok(Observation::Spent {
            output,
            spend,
            confirmations,
        })
    } else {
        ensure!(
            !utxo.is_null(),
            "Bitcoin output unavailable. For a spent deposit, provide the confirmed spend txid"
        );
        ensure!(
            utxo["bestblock"] == tip.hash.to_string()
                && utxo["confirmations"] == depth
                && utxo["coinbase"] == false
                && utxo["scriptPubKey"]["hex"] == hex::encode(output.script_pubkey.as_bytes()),
            "Bitcoin output disagrees with the active chain"
        );
        Ok(Observation::Unspent {
            output,
            confirmations: depth,
        })
    }
}

fn snapshot(
    app: &App,
    core: &Core,
    point: OutPoint,
    qbq_spend: Option<Hash32>,
    bitcoin: Option<(BtcPoint, Option<Txid>)>,
) -> Result<Snapshot> {
    ensure!(
        app.network == Network::Devnet,
        "Exchange is restricted to devnet"
    );
    let source = app.source().map_err(|e| anyhow!(e))?;
    ensure!(
        source.mode() == Mode::LocalFullNode,
        "Exchange needs your local full DNA"
    );
    let qt = source.refresh()?.tip;
    let started = Instant::now();
    check_dna(&source, qt)?;
    let bt = BtcTip::read(core)?;
    let qtime = qbq_time(&source, qt)?;
    let (output, qbq_spent_at) = qbq_output(&source, qt, point, qbq_spend)?;
    let qbq = (point, output);
    let btc = match bitcoin {
        Some((p, spend)) => Some((p, btc_output(core, &bt, p, spend)?)),
        None => None,
    };
    ensure!(
        bt == BtcTip::read(core)?,
        "Bitcoin chain changed. Refresh the swap"
    );
    check_dna(&source, qt)?;
    Ok(Snapshot {
        started,
        qtime,
        btime: bt.mtp,
        qbq,
        qbq_spent_at,
        btc,
    })
}

/// A buyer can recover an unspent Bitcoin deposit even while the QBQ
/// node is down or a previously recorded QBQ spend needs a fresh lookup.
/// Polling the BTC tip before and after the UTXO query guards against
/// combining a mature timestamp with an output from another branch.
pub(crate) fn check_btc_refund(core: &Core, contract: &Contract, point: BtcPoint) -> Result<()> {
    let started = Instant::now();
    let tip = BtcTip::read(core)?;
    let observed = btc_output(core, &tip, point, None)?;
    ensure!(
        tip == BtcTip::read(core)? && started.elapsed() <= Duration::from_secs(60),
        "Bitcoin chain changed or the observation expired. Retry the refund."
    );
    contract.check_btc_refund(&observed, tip.mtp)?;
    Ok(())
}

pub(crate) fn before_btc(
    app: &App,
    core: &Core,
    terms: &Terms,
    point: OutPoint,
) -> Result<Snapshot> {
    let contract = Contract::new(terms)?;
    let view = snapshot(app, core, point, None, None)?;
    contract.qbq_leg(&view, point)?;
    Ok(view)
}

pub(crate) fn observe(
    app: &App,
    core: &Core,
    terms: &Terms,
    deposits: &Deposits,
    qbq_spend: Option<&str>,
    btc_spend: Option<&str>,
) -> Result<Snapshot> {
    let contract = Contract::new(terms)?;
    let qid = qbq_spend
        .map(|s| parse_hash(s).context("Invalid QBQ spending txid"))
        .transpose()?;
    let bid = btc_spend.map(str::parse).transpose()?;
    let view = snapshot(
        app,
        core,
        deposits.qbq_point()?,
        qid,
        Some((deposits.btc_point()?, bid)),
    )?;
    contract.progress(&view, deposits)?;
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_untrusted_networks_and_stale_views() {
        let mut info = json!({"chain":"regtest","blocks":120,"headers":120,"initialblockdownload":false,
            "bestblockhash": "ab".repeat(32), "mediantime":1796200000 });
        assert_eq!(BtcTip::from_info(&info).unwrap().height, 120);
        for network in ["main", "test", "signet"] {
            info["chain"] = json!(network);
            assert!(BtcTip::from_info(&info).is_err());
        }
        info["chain"] = json!("regtest");
        info["initialblockdownload"] = json!(true);
        assert!(BtcTip::from_info(&info).is_err());
        info["initialblockdownload"] = json!(false);
        info["headers"] = json!(121);
        assert!(BtcTip::from_info(&info).is_err());

        let point = OutPoint {
            txid: [1; 32],
            index: 0,
        };
        let mut view = Snapshot {
            started: Instant::now(),
            qtime: 1,
            btime: 2,
            qbq: (point, Observation::Missing),
            qbq_spent_at: None,
            btc: None,
        };
        assert!(view.qbq(point).is_ok());
        assert!(view.qbq(OutPoint { index: 1, ..point }).is_err());
        assert!(view.btc(BtcPoint::null()).is_err());
        view.started -= Duration::from_secs(61);
        assert!(view.qbq(point).is_err());
        assert!(view.qbq_mtp().is_err());
    }
}
