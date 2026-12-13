//! Reconstruct a desktop public ticket offline. This never proves that
//! the named outpoints exist or that either deposit is spendable.

use crate::Result;
use qubiqoin_core::Network;
use qubiqoin_swap::{Contract, Deposits, Terms};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    terms: Terms,
    deposits: Deposits,
    side: String,
}

pub(super) fn inspect(raw: &str, network: Network) -> Result<Value> {
    if network != Network::Devnet {
        return Err("Exchange previews require QBQ devnet and Bitcoin regtest.".into());
    }
    // Deserialize the original string directly so duplicate keys cannot be
    // silently overwritten by a generic JSON parser.
    let ticket: Ticket = serde_json::from_str(raw)
        .map_err(|_| "Enter a public desktop ticket containing only terms, deposits and side.")?;
    if !matches!(ticket.side.as_str(), "buy" | "sell") {
        return Err("The ticket side must be buy or sell.".into());
    }
    ticket
        .deposits
        .qbq_point()
        .map_err(|_| "Invalid QBQ outpoint.")?;
    ticket
        .deposits
        .btc_point()
        .map_err(|_| "Invalid Bitcoin outpoint.")?;
    let contract = Contract::new(&ticket.terms).map_err(|e| e.to_string())?;
    Ok(json!({
        "swap": contract.preview(), "terms": ticket.terms,
        "deposits": ticket.deposits, "side": ticket.side, "fundingVerified": false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconstructs_only_strict_public_devnet_tickets() {
        let ticket = json!({
            "side":"sell",
            "terms":{
                "qbq_qubits":100_000_000, "btc_sats":10_000, "listed_at":1_800_000_000,
                "hashlock":"01".repeat(32), "seller_qbq":"02".repeat(32), "buyer_qbq":"03".repeat(32),
                "seller_btc":"0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
                "buyer_btc":"02c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5",
            },
            "deposits":{
                "qbq_txid":"04".repeat(32), "qbq_index":1,
                "btc_txid":"05".repeat(32), "btc_index":0,
            }
        });
        let read = |v: &Value| inspect(&v.to_string(), Network::Devnet);
        let result = read(&ticket).unwrap();
        assert!(
            result["swap"]["qbq_address"]
                .as_str()
                .unwrap()
                .starts_with("dqbq1")
        );
        assert!(
            result["swap"]["btc_address"]
                .as_str()
                .unwrap()
                .starts_with("bcrt1")
        );
        assert_eq!(result["fundingVerified"], false);
        assert!(inspect(&ticket.to_string(), Network::Mainnet).is_err());
        for field in ["", "deposits", "terms"] {
            let mut changed = ticket.clone();
            let obj = if field.is_empty() {
                &mut changed
            } else {
                &mut changed[field]
            };
            obj["preimage"] = json!("private");
            assert!(read(&changed).is_err());
        }
        let mut changed = ticket.clone();
        changed["deposits"]["btc_txid"] = json!("00".repeat(32));
        assert!(read(&changed).is_err());
        let mut changed = ticket;
        changed["side"] = json!("swap");
        assert!(read(&changed).is_err());
    }
}
