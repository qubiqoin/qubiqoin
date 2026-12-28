//! Compatibility for old deposits. No journal access, network clients, credentials,
//! transaction parsing or submission. Wallets check each hint against Full DNA.
use axum::{
    Json, Router,
    http::{StatusCode, header},
    routing::get,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Output {
    txid: String,
    vout: u32,
    unlock: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hints {
    version: u8,
    network: String,
    time: u64,
    outputs: Vec<Output>,
}

impl Hints {
    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 32768 {
            return None;
        }
        let h: Self = serde_json::from_slice(bytes).ok()?;
        let mut seen = HashSet::new();
        if h.network != "mainnet"
            || h.version != 2
            || h.outputs.len() > 128
            || !h.outputs.iter().all(|o| {
                o.txid.len() == 64
                    && o.txid
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                    && o.txid.bytes().any(|b| b != b'0')
                    && o.vout != u32::MAX
                    && (500_000_000..=4_102_444_800).contains(&o.unlock)
                    && seen.insert((&o.txid, o.vout))
            })
        {
            return None;
        }
        Some(h)
    }
    fn current(&self, time: u64) -> Self {
        Self {
            version: 2,
            network: "mainnet".into(),
            time,
            outputs: self
                .outputs
                .iter()
                .filter(|o| time <= o.unlock + 86400)
                .cloned()
                .collect(),
        }
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("Missing public snapshot")?;
    let hints = Arc::new(Hints::parse(&std::fs::read(path)?).ok_or("Invalid public snapshot")?);
    let route = get(move || async move {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        (
            [(header::CACHE_CONTROL, "no-store")],
            Json(hints.current(t)),
        )
    });
    let app = Router::new()
        .route("/v1/market/locked/recovery", route.clone())
        .route("/v1/recovery", route)
        .fallback(|| async {
            (
                StatusCode::GONE,
                [(header::CACHE_CONTROL, "no-store")],
                "This service has retired.",
            )
        });
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 40923)).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn return_window_and_strict_schema() {
        let row = json!({"txid":"ce".repeat(32),"vout":0,"unlock":1800000000});
        let mut data = json!({"version":2,"network":"mainnet","time":1,"outputs":[row]});
        let parse = |d: &serde_json::Value| Hints::parse(d.to_string().as_bytes());
        let h = parse(&data).unwrap();
        assert_eq!(h.current(1800086400).outputs.len(), 1);
        assert!(h.current(1800086401).outputs.is_empty());
        data["outputs"] = json!([row, row]);
        assert!(parse(&data).is_none());
        data["outputs"] = json!([row]);
        data["outputs"][0]["owner"] = json!("not accepted");
        assert!(parse(&data).is_none());
        data["outputs"] = json!([row]);
        data["network"] = json!("devnet");
        assert!(parse(&data).is_none());
    }
}
