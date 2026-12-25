//! Optional display-only BTC/USD. This relay never opens a price-provider
//! connection. Missing, stale or inconsistent results leave requests in BTC.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, io::Read, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    source: String,
    cents: u64,
    at: u64,
}

pub(super) fn read(path: &Path, now: u64) -> Option<Value> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 1024 {
        return None;
    }
    let mut bytes = Vec::with_capacity(1025);
    fs::File::open(path)
        .ok()?
        .take(1025)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 1024 {
        return None;
    }
    agree(serde_json::from_slice(&bytes).ok()?, now)
}

fn agree(mut samples: Vec<Observation>, now: u64) -> Option<Value> {
    if !(2..=3).contains(&samples.len()) {
        return None;
    }
    let mut names = Vec::new();
    for sample in &samples {
        let name = sample.source.as_str();
        if !matches!(name, "bitstamp" | "kraken" | "gemini")
            || names.contains(&name)
            || !(1..100_000_000_000).contains(&sample.cents)
        {
            return None;
        }
        names.push(name);
    }
    samples.retain(|s| s.at > 0 && s.at <= now && now - s.at < 120);
    samples.sort_by_key(|s| s.cents);
    let near = |a: u64, b: u64| a.max(b) * 100 <= a.min(b) * 102;
    if let [_, middle, _] = samples.as_slice() {
        let median = middle.cents;
        samples.retain(|s| near(median, s.cents));
    }
    let cents = match samples.as_slice() {
        [a, b] if near(a.cents, b.cents) => (a.cents + b.cents).div_ceil(2),
        [a, mid, b] if near(a.cents, b.cents) => mid.cents,
        _ => return None,
    };
    let at = samples.iter().map(|s| s.at).min()?;
    let sources: Vec<_> = samples.iter().map(|s| &s.source).collect();
    Some(json!({"version":1, "pair":"BTC/USD", "cents":cents, "at":at, "sources":sources}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quorum_uses_oldest_time_and_rejects_ambiguous_or_duplicate_sources() {
        let a = |cents| Observation {
            source: "bitstamp".into(),
            cents,
            at: 980,
        };
        let b = |cents| Observation {
            source: "kraken".into(),
            cents,
            at: 999,
        };
        let c = |cents| Observation {
            source: "gemini".into(),
            cents,
            at: 995,
        };
        let result = agree(vec![a(10000), b(10001), c(90000)], 1000).unwrap();
        assert_eq!(result["at"], 980);
        assert_eq!(result["cents"], 10001);
        assert_eq!(result["sources"], json!(["bitstamp", "kraken"]));
        assert_eq!(
            agree(vec![a(10000), b(10123), c(10200)], 1000).unwrap()["cents"],
            10123
        );
        for bad in [
            vec![a(10000), b(10200), c(10400)],
            vec![a(100), a(100), b(100)],
            vec![b(u64::MAX), c(10000)],
            vec![a(10000), b(10201)],
        ] {
            assert!(agree(bad, 1000).is_none());
        }
        assert!(agree(vec![a(100), b(100)], 1100).is_none());
        assert!(agree(vec![a(100), b(100)], 998).is_none());
    }

    #[test]
    fn bad_cache_never_creates_an_estimate() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("quote.json");
        assert!(read(&file, 1000).is_none());
        let data = json!([{"source":"bitstamp","cents":100,"at":998},{"source":"kraken","cents":102,"at":999}]);
        fs::write(&file, data.to_string()).unwrap();
        assert_eq!(read(&file, 1000).unwrap()["cents"], 101);
        fs::write(&file, format!("{}{}", data, " ".repeat(1025))).unwrap();
        assert!(read(&file, 1000).is_none());
        fs::write(&file, "invalid").unwrap();
        assert!(read(&file, 1000).is_none());
    }
}
