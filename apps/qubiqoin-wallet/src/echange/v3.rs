//! No wallet, private keys, mutable ticket files or transaction submission.
use super::{App, Core};
use crate::observer::v3::{self, Snapshot};
use anyhow::{Context, Result, ensure};
use qubiqoin_swap::{
    ChainView, Leg, Observation,
    v3::{Agreement, BuyerClaim, NetworkPair, Trade, View},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    agreement: Agreement,
    buyer_claim: Option<BuyerClaim>,
    #[serde(default)]
    bitcoin_only: bool,
    #[serde(default)]
    recover: bool,
}

fn parse(input: Value) -> Result<(Request, Trade)> {
    let request: Request = serde_json::from_value(input.clone())?;
    ensure!(
        input["agreement"] == serde_json::to_value(&request.agreement)?,
        "Unexpected V3 terms"
    );
    let trade = Trade::for_pair(NetworkPair::DevnetRegtest, &request.agreement)?;
    ensure!(
        !request.recover || (!request.bitcoin_only && request.buyer_claim.is_some()),
        "Recovery needs a buyer authorization and both local nodes"
    );
    if let Some(proof) = &request.buyer_claim {
        trade.verify_claim(trade.expected_rollover(), proof)?;
    }
    Ok((request, trade))
}

pub(super) fn observe(app: &App, input: Value) -> Result<Value> {
    ensure!(app.devnet(), "V3 requires QBQ devnet");
    let (request, trade) = parse(input)?;
    let core = Core::connect(app)?;
    let view = if request.bitcoin_only {
        v3::bitcoin_only(&core, &request.agreement, trade.expected_rollover())?
    } else {
        v3::observe(app, &core, &request.agreement)?
    };
    report(&request, &trade, &view)
}

fn report(request: &Request, trade: &Trade, view: &Snapshot) -> Result<Value> {
    let deposits = view.deposits()?;
    let schedule = trade.schedule();
    let btc_mtp = view.btc_mtp()?;
    let mut result = json!({
        "version":3, "bitcoin_only":request.bitcoin_only,
        "buyer_claim_verified":request.buyer_claim.is_some(),
        "btc_mtp":btc_mtp, "btc_refund":schedule.btc_refund, "deposits":deposits,
        "settled":false, "recovery":null
    });
    if let Some(ids) = deposits.as_ref() {
        result["bitcoin"] = match view.btc(ids.btc_point()?)? {
            Observation::Unspent { confirmations, .. } => {
                json!({"spent":false,"confirmations":confirmations})
            }
            Observation::Spent {
                confirmations,
                spend,
                ..
            } => {
                json!({"spent":true,"confirmations":confirmations,"txid":spend.compute_txid().to_string()})
            }
            Observation::Missing => anyhow::bail!("Missing Bitcoin deposit"),
        };
    }
    if request.bitcoin_only {
        return Ok(result);
    }
    let pre = qubiqoin_core::OutPoint {
        txid: crate::chain::parse_hash(&request.agreement.prelock_txid)
            .context("Invalid prelock")?,
        index: request.agreement.prelock_index,
    };
    result["prelock_sixth_mtp"] = json!(view.prelock_sixth_mtp(pre)?);
    result["qbq_height"] = json!(view.qbq_height()?);
    result["qbq_mtp"] = json!(view.qbq_mtp()?);
    result["qbq_refund"] = json!(schedule.qbq_refund);
    if let Some(point) = view.rollover() {
        result["rollover"] = json!({"txid":hex::encode(point.txid),"index":point.index});
        result["qbq"] = match view.qbq(point)? {
            Observation::Unspent { confirmations, .. } => {
                json!({"spent":false,"confirmations":confirmations})
            }
            Observation::Spent {
                confirmations,
                spend,
                ..
            } => {
                json!({"spent":true,"confirmations":confirmations,"txid":hex::encode(spend.txid())})
            }
            Observation::Missing => anyhow::bail!("Missing QBQ rollover"),
        };
    }
    if let Some(ids) = deposits.as_ref() {
        let (qbq, btc) = trade.legs(view, ids)?;
        result["legs"] = json!({"qbq":qbq, "btc":btc});
        // This inspector has no order journal. It cannot prove exclusive
        // collateral. Failed assessment must never suppress claim recovery.
        let assessment = qubiqoin_swap::escrow::assess(
            view,
            NetworkPair::DevnetRegtest,
            &request.agreement,
            ids,
            request.buyer_claim.as_ref(),
            qubiqoin_swap::escrow::OrderStatus::Active {
                expires_at: schedule.reveal_before,
            },
            &[],
        );
        result["collateral"] = json!({
            "scope":"standalone_ticket",
            "other_reservations_checked":false,
            "spend_authority":false,
            "observation":assessment.ok()
        });
        result["settled"] = json!(qbq == Leg::Claimed && btc == Leg::Claimed);
    }
    if request.recover {
        let tx = trade.complete_claim(
            view,
            deposits.as_ref().context("Missing Bitcoin funding")?,
            request
                .buyer_claim
                .as_ref()
                .context("Missing buyer authorization")?,
        )?;
        result["recovery"] = json!({"txid":hex::encode(tx.txid()), "hex":hex::encode(tx.to_bytes()),
            "buyer_qubits":tx.outputs[0].value(),"submitted":false});
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitcoin::regtest;
    use qubiqoin_core::now;
    use qubiqoin_swap::{
        DAY, HOLD, Terms,
        bitcoin::{
            self, Address, FeeRate,
            secp256k1::{Secp256k1, SecretKey},
        },
        v3::Listing,
    };

    fn agreement() -> Agreement {
        let key = |i| {
            SecretKey::from_slice(&[i; 32])
                .unwrap()
                .public_key(&Secp256k1::signing_only())
                .to_string()
        };
        let listed_at = now() - 2 * DAY;
        Agreement {
            listing: Listing::devnet([1; 32], listed_at - HOLD, 2_000_000),
            prelock_txid: "bc".repeat(32),
            prelock_index: 0,
            swap: Terms {
                listed_at,
                qbq_qubits: 1_950_000,
                btc_sats: 100_000,
                seller_qbq: "ab".repeat(32),
                buyer_qbq: "cd".repeat(32),
                hashlock: "ef".repeat(32),
                seller_btc: key(2),
                buyer_btc: key(3),
            },
        }
    }

    #[test]
    fn strict_observer_input() {
        let a = agreement();
        assert!(parse(json!({"agreement":a})).is_ok());
        assert!(parse(json!({"agreement":a,"recover":true})).is_err());
        assert!(parse(json!({"agreement":a,"broadcast":true})).is_err());
        assert!(parse(json!({"agreement":a,"btc_txid":"00".repeat(32)})).is_err());
        assert!(
            parse(json!({"agreement":a,"buyer_claim":{"version":1,"psqt":"bad","fee_rate":1000}}))
                .is_err()
        );
        let mut bad = json!({"agreement":a});
        bad["agreement"]["swap"]["secret"] = json!("hidden");
        assert!(parse(bad).is_err());
        let mut main = a;
        main.listing = Listing::for_pair(
            NetworkPair::MainnetBitcoin,
            [1; 32],
            main.listing.start,
            main.listing.gross_qubits,
        );
        assert!(parse(json!({"agreement":main})).is_err());
    }

    #[test]
    #[ignore = "requires isolated Bitcoin Core in QBQ_REGTEST_BIN"]
    fn regtest_detects_funding_pending_refund_and_conflicting_payments() {
        let node = regtest::Regtest::start(now());
        let (port, cookie) = node.test_endpoint();
        let core = Core {
            network: bitcoin::Network::Regtest,
            url: format!("http://127.0.0.1:{port}/wallet/qbq-regtest"),
            cookie: zeroize::Zeroizing::new(std::fs::read_to_string(cookie).unwrap()),
            client: reqwest::blocking::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap(),
        };
        let a = agreement();
        let (request, trade) = parse(json!({"agreement":a,"bitcoin_only":true})).unwrap();
        let point = trade.expected_rollover();
        let watch = || v3::bitcoin_only(&core, &a, point).unwrap();
        let output = trade.observation_output(point).unwrap();
        let dest = Address::from_script(&output.script_pubkey, bitcoin::Network::Regtest)
            .unwrap()
            .to_string();
        assert!(watch().deposits().unwrap().is_none());
        let fund = node.fund(&dest, a.swap.btc_sats);
        let view = watch();
        assert!(view.qbq_height().is_err());
        let ids = view.deposits().unwrap().unwrap();
        assert_eq!(ids.btc_txid, fund.compute_txid().to_string());
        let summary = report(&request, &trade, &view).unwrap();
        assert_eq!(summary["bitcoin"]["confirmations"], 6);
        assert_eq!(summary["settled"], false);
        let key = SecretKey::from_slice(&[3; 32]).unwrap();
        let refund = trade
            .refund_btc(&view, &ids, &key, FeeRate::from_sat_per_vb(2).unwrap())
            .unwrap();
        // These RPC writes are confined to this test's private regtest.
        let raw = bitcoin::consensus::encode::serialize_hex(&refund);
        core.rpc("sendrawtransaction", json!([raw])).unwrap();
        let pending = report(&request, &trade, &watch()).unwrap();
        assert_eq!(pending["bitcoin"]["spent"], true);
        assert_eq!(pending["bitcoin"]["confirmations"], 0);
        core.rpc("generatetoaddress", json!([6, node.payout().to_string()]))
            .unwrap();
        let mined = report(&request, &trade, &watch()).unwrap();
        assert_eq!(mined["bitcoin"]["txid"], refund.compute_txid().to_string());
        assert_eq!(mined["bitcoin"]["confirmations"], 6);
        core.rpc("sendtoaddress", json!([dest, "0.00100000"]))
            .unwrap();
        let duplicate = watch();
        assert_eq!(duplicate.bitcoin_deposits(&output).unwrap().len(), 2);
        assert!(duplicate.deposits().is_err());
    }
}
