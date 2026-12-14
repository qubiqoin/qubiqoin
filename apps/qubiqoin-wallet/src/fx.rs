//! Optional, display-only BTC/USD estimate for the local wallet. No wallet
//! state, credentials or user-supplied addresses enter these requests.

use anyhow::{Result, anyhow};
use parking_lot::Mutex;
use reqwest::{StatusCode, blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_AGE: u64 = 120;
const REFRESH: Duration = Duration::from_secs(20);
const MAX_BYTES: u64 = 16 * 1024;
const REQUEST_TIME: Duration = Duration::from_secs(4);
const UNAVAILABLE: &str = "BTC/USD unavailable. Two recent exchange prices must agree.";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Source {
    Bitstamp,
    Kraken,
    Gemini,
}

const SOURCES: [Source; 3] = [Source::Bitstamp, Source::Kraken, Source::Gemini];

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Bitstamp => "bitstamp",
            Self::Kraken => "kraken",
            Self::Gemini => "gemini",
        }
    }

    fn url(self) -> &'static str {
        match self {
            Self::Bitstamp => "https://www.bitstamp.net/api/v2/ticker/btcusd/",
            Self::Kraken => "https://api.kraken.com/0/public/Trades?pair=XBTUSD&count=1",
            // Gemini's ticker only timestamps the volume window. Use the trade itself.
            Self::Gemini => "https://api.gemini.com/v1/trades/btcusd?limit_trades=1",
        }
    }

    fn parse(self, body: &[u8]) -> Option<Price> {
        if body.len() as u64 > MAX_BYTES {
            return None;
        }
        let data: Value = serde_json::from_slice(body).ok()?;
        let (price, at) = match self {
            Self::Bitstamp => {
                if data["market_type"] != "SPOT" {
                    return None;
                }
                let stamp = data["timestamp"].as_str()?;
                if !stamp.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                (data["last"].as_str()?, stamp.parse().ok()?)
            }
            Self::Kraken => {
                if !data["error"].as_array()?.is_empty() {
                    return None;
                }
                let [trade] = data["result"]["XXBTZUSD"].as_array()?.as_slice() else {
                    return None;
                };
                // Kraken returns fractional Unix seconds. Only time is truncated;
                // all price calculations use exact integer cents.
                let seconds = trade[2].as_f64()?;
                if !(1.0..10_000_000_000.0).contains(&seconds) {
                    return None;
                }
                (trade[0].as_str()?, seconds as u64)
            }
            Self::Gemini => {
                let [trade] = data.as_array()?.as_slice() else {
                    return None;
                };
                let at = trade["timestamp"].as_u64()?;
                if trade["exchange"] != "gemini" || trade["timestampms"].as_u64()? / 1000 != at {
                    return None;
                }
                (trade["price"].as_str()?, at)
            }
        };
        Some(Price {
            source: self,
            cents: cents(price)?,
            at,
        })
    }

    fn fetch(self, deadline: Instant) -> Option<Price> {
        let client = Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(REQUEST_TIME)
            .build()
            .ok()?;
        let response = client
            .get(self.url())
            .timeout(deadline.checked_duration_since(Instant::now())?)
            .header("Accept", "application/json")
            .send()
            .ok()?;
        if response.status() != StatusCode::OK
            || response.content_length().is_some_and(|len| len > MAX_BYTES)
        {
            return None;
        }
        let mut body = Vec::new();
        response.take(MAX_BYTES + 1).read_to_end(&mut body).ok()?;
        self.parse(&body)
    }
}

// Accept trailing zeroes, e.g. "46700.10000". Reject fractional cents.
fn cents(price: &str) -> Option<u64> {
    let (whole, fraction) = price.split_once('.').unwrap_or((price, "00"));
    if !(1..=9).contains(&whole.len())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !(1..=8).contains(&fraction.len())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.bytes().skip(2).any(|b| b != b'0')
    {
        return None;
    }
    let mut digits = fraction.bytes();
    let minor = 10 * (digits.next()? - b'0') + (digits.next().unwrap_or(b'0') - b'0');
    let result = whole.parse::<u64>().ok()? * 100 + u64::from(minor);
    (result > 0).then_some(result)
}

#[derive(Clone, Copy)]
struct Price {
    source: Source,
    cents: u64,
    at: u64,
}

struct Quote {
    cents: u64,
    at: u64,
    sources: Vec<&'static str>,
}

fn fresh(at: u64, now: u64) -> bool {
    at > 0 && at <= now && now - at < MAX_AGE
}

fn consensus(prices: impl IntoIterator<Item = Price>, now: u64) -> Option<Quote> {
    let mut prices: Vec<_> = prices.into_iter().filter(|p| fresh(p.at, now)).collect();
    prices.sort_by_key(|p| p.cents);
    let agrees = |a: u64, b: u64| a.max(b) * 100 <= a.min(b) * 102;
    // A clear outlier can be discarded. Reject ambiguous chains such as
    // 100, 102, 104 where only the middle quote agrees with both others.
    if let [_, mid, _] = prices.as_slice() {
        let middle = mid.cents;
        prices.retain(|p| agrees(p.cents, middle));
    }
    let cents = match prices.as_slice() {
        [lo, hi] if agrees(lo.cents, hi.cents) => (lo.cents + hi.cents).div_ceil(2),
        [lo, mid, hi] if agrees(lo.cents, hi.cents) => mid.cents,
        _ => return None,
    };
    prices.sort_by_key(|p| p.source);
    if prices.windows(2).any(|w| w[0].source == w[1].source) {
        return None;
    }
    let at = prices.iter().map(|p| p.at).min()?;
    let sources = prices.iter().map(|p| p.source.name()).collect();
    Some(Quote { cents, at, sources })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn refresh() -> Option<Quote> {
    // OS DNS resolution or HTTP client teardown can outlive a request timeout.
    // Never wait for those threads past the deadline or overlap a slow source.
    static SLOTS: [Mutex<()>; SOURCES.len()] = [const { Mutex::new(()) }; SOURCES.len()];
    let deadline = Instant::now() + REQUEST_TIME;
    let (tx, rx) = mpsc::sync_channel(SOURCES.len());
    for (source, slot) in SOURCES.into_iter().zip(&SLOTS) {
        let sender = tx.clone();
        let _ = thread::Builder::new().spawn(move || {
            let Some(_guard) = slot.try_lock() else {
                return;
            };
            let _ = sender.send(source.fetch(deadline));
        });
    }
    drop(tx);
    let mut prices = Vec::with_capacity(SOURCES.len());
    for _ in SOURCES {
        let Ok(price) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) else {
            break;
        };
        prices.extend(price);
    }
    consensus(prices, now())
}

#[derive(Default)]
struct Cache {
    last: Option<(Instant, Option<Quote>)>,
}

impl Cache {
    fn read(
        &mut self,
        fetch: impl FnOnce() -> Option<Quote>,
        clock: impl FnOnce() -> u64,
    ) -> Result<Value> {
        if self
            .last
            .as_ref()
            .is_none_or(|(time, _)| time.elapsed() >= REFRESH)
        {
            let result = fetch();
            // Also limit unsuccessful attempts. Never renew a previous timestamp.
            self.last = Some((Instant::now(), result));
        }
        let current = clock();
        let price = self
            .last
            .as_ref()
            .and_then(|(_, quote)| quote.as_ref())
            .filter(|price| fresh(price.at, current))
            .ok_or_else(|| anyhow!(UNAVAILABLE))?;
        Ok(json!({
            "version": 1, "pair": "BTC/USD", "cents": price.cents,
            "at": price.at, "sources": price.sources,
        }))
    }
}

/// Call on a blocking worker after the user opts in. The lock belongs only to
/// this feed and coalesces concurrent callers, including across wallet views.
pub(crate) fn quote() -> Result<Value> {
    static CACHE: Mutex<Cache> = Mutex::new(Cache { last: None });
    CACHE.lock().read(refresh, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Source::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NOW: u64 = 1_700_000_100;

    fn price(source: Source, cents: u64, at: u64) -> Price {
        Price { source, cents, at }
    }

    #[test]
    fn exchange_formats_keep_source_time_and_exact_cents() {
        let bitstamp = Bitstamp
            .parse(br#"{"timestamp":"1700000010","last":"10000.06","market_type":"SPOT"}"#)
            .unwrap();
        let kraken = Kraken
            .parse(
                br#"{"error":[],"result":{
            "XXBTZUSD":[["9999.20000","0.1",1700000000.9,"b","m","",1]],
            "last":"1700000000900000000"
        }}"#,
            )
            .unwrap();
        let gemini = Gemini
            .parse(
                br#"[{
            "timestamp":1700000099,"timestampms":1700000099396,"tid":1,
            "price":"10002","amount":"0.2","exchange":"gemini","type":"buy"
        }]"#,
            )
            .unwrap();
        assert_eq!((bitstamp.cents, bitstamp.at), (1_000_006, NOW - 90));
        assert_eq!((kraken.cents, kraken.at), (999_920, NOW - 100));
        assert_eq!((gemini.cents, gemini.at), (1_000_200, NOW - 1));
        let result = Cache::default()
            .read(|| consensus([gemini, kraken, bitstamp], NOW), || NOW)
            .unwrap();
        assert_eq!(
            result,
            json!({
                "version": 1, "pair":"BTC/USD", "cents": 1_000_006, "at":NOW - 100,
                "sources": ["bitstamp","kraken","gemini"]
            })
        );
    }

    #[test]
    fn reject_invalid_prices_pairs_errors_and_large_responses() {
        for invalid in [
            "",
            ".99",
            "1.",
            "0",
            "-55",
            "+1",
            "NaN",
            " 99",
            "1e5",
            "0.001",
            "1.1.1",
            "1.010000001",
            "999999999999999999",
        ] {
            assert_eq!(cents(invalid), None, "{invalid}");
        }
        assert_eq!(cents("0.01"), Some(1));
        assert_eq!(cents("15.9"), Some(1590));
        assert!(
            Bitstamp
                .parse(br#"{"last":"10.99","timestamp":"10","market_type":"PERPETUAL"}"#)
                .is_none()
        );
        assert!(
            Bitstamp
                .parse(br#"{"last":10.99,"timestamp":"10","market_type":"SPOT"}"#)
                .is_none()
        );
        assert!(
            Kraken
                .parse(br#"{"error":["unavailable"],"result":{"XXBTZUSD":[["1","1",23]]}}"#)
                .is_none()
        );
        assert!(
            Kraken
                .parse(br#"{"error":[],"result":{"XXBTZEUR":[["1","1",23]]}}"#)
                .is_none()
        );
        assert!(
            Gemini
                .parse(
                    br#"[{"exchange":"gemini","price":"1","timestamp":123,"timestampms":124000}]"#
                )
                .is_none()
        );
        let mut huge = br#"{"last":"100","market_type":"SPOT","timestamp":"100"}"#.to_vec();
        huge.resize(MAX_BYTES as usize + 1, b' ');
        assert!(Bitstamp.parse(&huge).is_none());
    }

    #[test]
    fn agreeing_pair_uses_half_up_midpoint_and_excludes_outliers() {
        let a = price(Bitstamp, 10_000, NOW);
        let b = price(Kraken, 10_101, NOW - 4);
        for excluded in [
            price(Gemini, 80_000, NOW - 30),
            price(Gemini, 3_000, NOW - 30),
            price(Gemini, 10_099, NOW - MAX_AGE),
            price(Gemini, 10_099, NOW + 1),
        ] {
            let result = consensus([a, b, excluded], NOW).unwrap();
            assert_eq!(result.cents, 10_051);
            assert_eq!(result.at, NOW - 4);
            assert_eq!(result.sources, ["bitstamp", "kraken"]);
        }
    }

    #[test]
    fn require_two_distinct_fresh_sources_and_a_two_percent_maximum_spread() {
        let a = price(Bitstamp, 10_000, NOW);
        let b = price(Kraken, 10_200, NOW);
        assert!(consensus([a, b], NOW).is_some());
        assert!(consensus([a, price(Kraken, 10_201, NOW)], NOW).is_none());
        assert!(consensus([a, b, price(Gemini, 10_400, NOW)], NOW).is_none());
        assert!(consensus([a, price(Gemini, 10_000, NOW + 2)], NOW).is_none());
        assert!(consensus([a, price(Gemini, 10_000, NOW - MAX_AGE)], NOW).is_none());
        assert!(consensus([a, a], NOW).is_none());
        assert!(consensus([a], NOW).is_none());
        assert!(consensus([], NOW).is_none());
    }

    #[test]
    fn coalesce_callers_rate_limit_failures_and_recheck_expiry_on_every_read() {
        let cache = Mutex::new(Cache::default());
        let attempts = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let result = cache
                        .lock()
                        .read(
                            || {
                                attempts.fetch_add(1, Ordering::Relaxed);
                                consensus(
                                    [price(Kraken, 200, NOW - 119), price(Gemini, 200, NOW)],
                                    NOW,
                                )
                            },
                            || NOW,
                        )
                        .unwrap();
                    assert_eq!(result["cents"], 200);
                });
            }
        });
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        let mut cache = cache.lock();
        assert!(cache.read(|| panic!("early retry"), || NOW + 1).is_err());
        cache.last.as_mut().unwrap().0 -= REFRESH;
        assert!(cache.read(|| None, || NOW).is_err());
        assert!(
            cache
                .read(|| panic!("early retry after failure"), || NOW)
                .is_err()
        );
    }

    #[test]
    #[ignore = "contacts Bitstamp, Kraken and Gemini over public HTTPS"]
    fn live_btc_usd() {
        let result = quote().unwrap();
        assert!(fresh(result["at"].as_u64().unwrap(), now()));
        assert!(result["cents"].as_u64().unwrap() > 0);
        assert!((2..=3).contains(&result["sources"].as_array().unwrap().len()));
        assert_eq!(result, quote().unwrap());
        eprintln!(
            "BTC/USD contributors {} at {}",
            result["sources"], result["at"]
        );
    }
}
