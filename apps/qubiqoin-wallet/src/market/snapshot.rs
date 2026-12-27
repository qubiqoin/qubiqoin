//! Public Mainnet v1 carries signed *requests* only. Reject inconsistent
//! indexes before using them for capacity, presence or display. Consistency
//! cannot establish completeness, ownership or funding.
use super::{Value, market};
use std::collections::{BTreeMap, BTreeSet};

fn hash(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| market::is_hex(s, 64))
}

pub(super) fn valid(data: &Value, now: u64) -> bool {
    validate(data, now).is_some()
}

fn validate(data: &Value, now: u64) -> Option<()> {
    let time = data["time"].as_u64()?;
    let requests = data["requests"].as_array()?;
    let activity = data["activity"].as_array()?;
    if data["version"] != 1
        || data["network"] != "mainnet"
        || data["pair"] != "QBQ/BTC"
        || data["settlement"] != false
        || !data.get("price")?.is_null()
        || !data["orders"].as_array()?.is_empty()
        || !data["trades"].as_array()?.is_empty()
        || time.abs_diff(now) >= market::SKEW
        || activity.len() > 1024
        || requests.len() > activity.len()
    {
        return None;
    }
    let mut active = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for row in activity {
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
            || (!row["maker_online_until"].is_null()
                && row["maker_online_until"].as_u64()? > time.saturating_add(market::PRESENCE_TTL))
        {
            return None;
        }
        match row["state"].as_str()? {
            "open" | "matched" if expires > time && (row["state"] == "open") == taker.is_null() => {
                active.insert(id, row);
            }
            "cancelled" => {}
            "expired" if expires <= time => {}
            _ => return None,
        }
    }
    // Removing by ID enforces exact membership independently of list order.
    for row in requests {
        if active.remove(hash(&row["id"])?)? != row {
            return None;
        }
    }
    active.is_empty().then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 1_800_000_000;
    fn sample() -> Value {
        let row = json!({"id":"a".repeat(64),"maker":"b".repeat(64),"taker":null,
            "side":"buy","state":"open","created":NOW-60,"updated":NOW-58,
            "expires":NOW+3500,"qbq_qubits":100000,"btc_sats":2000});
        json!({"version":1,"network":"mainnet","pair":"QBQ/BTC","settlement":false,
            "time":NOW,"orders":[],"trades":[],"price":null,"requests":[row],"activity":[row]})
    }

    #[test]
    fn request_only_feed_rejects_claimed_fills_and_inconsistent_indexes() {
        let data = sample();
        assert!(valid(&data, NOW));
        assert!(!valid(&data, NOW + market::SKEW));
        for (key, value) in [
            ("settlement", json!(true)),
            ("orders", json!([{}])),
            ("trades", json!([{}])),
            ("price", json!({"confidence":100})),
            ("activity", json!([])),
            ("requests", json!([])),
        ] {
            let mut changed = data.clone();
            changed[key] = value;
            assert!(!valid(&changed, NOW), "{key}");
        }
        let mut changed = data.clone();
        changed["requests"][0]["btc_sats"] = json!(2001);
        assert!(!valid(&changed, NOW));
        let mut duplicate = data.clone();
        duplicate["activity"]
            .as_array_mut()
            .unwrap()
            .push(data["activity"][0].clone());
        assert!(!valid(&duplicate, NOW));
        let mut cancelled = data;
        cancelled["activity"][0]["state"] = json!("cancelled");
        cancelled["requests"] = json!([]);
        assert!(valid(&cancelled, NOW));
    }
}
