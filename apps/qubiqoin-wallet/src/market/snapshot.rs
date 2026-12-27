//! Accept only the cancellation archive. Neither legacy nor closed rows
//! are active offers, execution records or proof of funds.
use super::{Value, market};
use std::collections::BTreeSet;

fn hash(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| market::is_hex(s, 64))
}

pub(super) fn valid(data: &Value, now: u64) -> bool {
    validate(data, now).is_some()
}

fn validate(data: &Value, now: u64) -> Option<()> {
    let time = data["time"].as_u64()?;
    let legacy = data["legacy_requests"].as_array()?;
    let activity = data["activity"].as_array()?;
    if data["version"] != 1
        || data["network"] != "mainnet"
        || data["pair"] != "QBQ/BTC"
        || data["mode"] != "cancel_only"
        || data["settlement"] != false
        || !data["requests"].as_array()?.is_empty()
        || !data["history"].as_array()?.is_empty()
        || !data.get("price")?.is_null()
        || !data["orders"].as_array()?.is_empty()
        || !data["trades"].as_array()?.is_empty()
        || time.abs_diff(now) >= market::SKEW
        || activity.len() + legacy.len() > 1024
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    for (i, row) in legacy.iter().chain(activity).enumerate() {
        let id = hash(&row["id"])?;
        let maker = hash(&row["maker"])?;
        let taker = row.get("taker")?;
        let created = row["created"].as_u64()?;
        let expires = row["expires"].as_u64()?;
        let updated = row["updated"].as_u64()?;
        if !seen.insert(id)
            || (!taker.is_null() && hash(taker)? == maker)
            || !matches!(row["side"].as_str()?, "buy" | "sell")
            || !(100_000..=2_100_000_000_000_000).contains(&row["qbq_qubits"].as_u64()?)
            || !(2_000..=2_100_000_000_000_000).contains(&row["btc_sats"].as_u64()?)
            || !(500_000_000..=4_102_444_800).contains(&created)
            || !(600..=market::LIFETIME).contains(&expires.checked_sub(created)?)
            || updated.saturating_add(market::SKEW) < created
            || updated > time
            || updated > expires
            || !row.get("maker_online_until")?.is_null()
        {
            return None;
        }
        match (i < legacy.len(), row["state"].as_str()?) {
            (true, "open") if expires > time && taker.is_null() => {}
            (true, "matched") if expires > time && !taker.is_null() => {}
            (false, "cancelled") => {}
            (false, "expired") if expires <= time => {}
            _ => return None,
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const NOW: u64 = 1_800_000_000;
    #[test]
    fn mainnet_accepts_only_an_archive_without_prices_or_trading() {
        let row = json!({"id":"a".repeat(64),"maker":"b".repeat(64),"taker":null,
            "side":"buy","state":"open","created":NOW-60,"updated":NOW-58,
            "expires":NOW+3500,"qbq_qubits":100000,"btc_sats":2000,"maker_online_until":null});
        let data = json!({"version":1,"mode":"cancel_only","network":"mainnet","pair":"QBQ/BTC",
            "time":NOW,"settlement":false,"price":null,"orders":[],"trades":[],"requests":[],
            "history":[],"legacy_requests":[row],"activity":[]});
        assert!(valid(&data, NOW));
        assert!(!valid(&data, NOW + market::SKEW));
        for (field, value) in [
            ("mode", json!("live")),
            ("price", json!(0)),
            ("orders", json!([row])),
            ("requests", json!([row])),
            ("activity", json!([row])),
            ("trades", json!([{}])),
            ("history", json!([{}])),
            ("settlement", json!(true)),
            ("legacy_requests", json!([row, row])),
        ] {
            let mut changed = data.clone();
            changed[field] = value;
            assert!(!valid(&changed, NOW), "{field}");
        }
        let mut changed = data.clone();
        changed["legacy_requests"][0]["maker_online_until"] = json!(NOW + 30);
        assert!(!valid(&changed, NOW));
        let mut closed = data;
        closed["legacy_requests"] = json!([]);
        closed["activity"] = json!([row]);
        assert!(!valid(&closed, NOW));
        closed["activity"][0]["state"] = json!("cancelled");
        assert!(valid(&closed, NOW));
    }
}
