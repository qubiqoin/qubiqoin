//! What the full-screen dashboard and the live DNA Map are given: the
//! chain as the DNA (or the Light DNA node) reports it, read, bounded and
//! cached here.
//!
//! Every figure comes from the node's own API and says so by its name:
//!
//! * `stats`: `GET /v1/stats` (network hashrate, difficulty and block time
//!   over time; the node's estimates from the chain).
//! * `blocks`: `GET /v1/blocks` (the last blocks, the time between them,
//!   and whether the header pays the address this wallet mines to).
//! * `mempool`: `GET /v1/mempool` (count, size, and the newest entries,
//!   by a short id, so the page can pulse once per transaction that
//!   really arrived).
//! * `netmap`: `GET /v1/netmap`, through the same cleaning as the DNA tab
//!   (counts per country, never a node's place).
//!
//! A dashboard runs for days. The answers are kept and asked for again at
//! most every [`STATS_EVERY`], [`NETMAP_EVERY`] and [`MEMPOOL_EVERY`], and
//! the blocks only when the tip moved, whatever the number of windows; an
//! answer that fails keeps the last one that did not, with its age.

use crate::app::App;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const STATS_EVERY: Duration = Duration::from_secs(60);
pub const NETMAP_EVERY: Duration = Duration::from_secs(30);
pub const MEMPOOL_EVERY: Duration = Duration::from_secs(2);
/// The blocks shown.
pub const BLOCKS: usize = 60;
/// The newest mempool entries passed on.
pub const RECENT_TXS: usize = 40;

/// The ranges of `/v1/stats` the dashboard may ask for.
pub fn range_ok(r: &str) -> bool {
    ["1h", "24h", "7d"].contains(&r)
}

/// `GET /v1/stats`: at most 240 points, oldest first, every figure a
/// finite number or `null`.
pub fn clean_stats(v: &Value) -> Value {
    let num = |x: &Value| {
        x.as_f64()
            .or_else(|| x.as_str().and_then(|s| s.parse::<f64>().ok()))
            .filter(|f| f.is_finite() && *f >= 0.0)
    };
    let mut points: Vec<Value> = v["points"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| {
            Some(json!({
                "time": p["time"].as_u64()?,
                "height": p["height"].as_u64(),
                "hashrate": num(&p["hashrate"]),
                // A decimal string of a 128-bit number; a float is enough to draw it.
                "difficulty": num(&p["difficulty"]),
                "block_time": num(&p["block_time"]),
            }))
        })
        .take(240)
        .collect();
    points.sort_by_key(|p| p["time"].as_u64());
    json!({ "range": v["range"].as_str().filter(|r| range_ok(r)), "points": points })
}

/// `GET /v1/blocks`: newest first, with the seconds since the block before
/// (from the timestamps in the headers, which miners set: an interval can
/// be negative or long) and whether the block pays `mine`.
pub fn clean_blocks(v: &Value, mine: Option<&str>) -> Value {
    let list = v["blocks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for (i, b) in list.iter().take(BLOCKS).enumerate() {
        let (Some(height), Some(time)) = (b["height"].as_u64(), b["time"].as_u64()) else {
            continue;
        };
        let before = list
            .get(i + 1)
            .filter(|p| p["height"].as_u64() == Some(height.saturating_sub(1)))
            .and_then(|p| p["time"].as_u64());
        let interval = before.map(|t| time as i64 - t as i64);
        let pays = b["miner"].as_str();
        out.push(json!({
            "height": height,
            "time": time,
            "interval": interval,
            "mine": mine.is_some_and(|m| !m.is_empty() && pays == Some(m)),
            "txs": b["txs"].as_u64(),
            "shares": b["shares"].as_u64(),
            "size": b["size"].as_u64(),
        }));
    }
    Value::Array(out)
}

/// `GET /v1/mempool`: the count and size, and the newest entries by a
/// short id (16 hex digits of the txid), newest first.
pub fn clean_mempool(v: &Value) -> Value {
    let mut recent: Vec<Value> = v["txs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .take(500)
        .filter_map(|t| {
            let id = t["txid"]
                .as_str()
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))?;
            Some(json!({
                "id": id[..16].to_ascii_lowercase(),
                "added": t["added"].as_u64(),
                "size": t["size"].as_u64(),
                "fee_per_kb": t["fee_per_kb"].as_u64(),
            }))
        })
        .collect();
    recent.sort_by(|a, b| b["added"].as_u64().cmp(&a["added"].as_u64()));
    recent.truncate(RECENT_TXS);
    json!({
        "count": v["count"].as_u64(),
        "bytes": v["bytes"].as_u64(),
        "recent": recent,
    })
}

/// One answer kept: when it was asked for, and what came back.
struct Kept {
    at: Instant,
    value: Value,
}

/// What is kept for one node.
#[derive(Default)]
pub struct Cache {
    source: String,
    stats: Vec<(String, Kept)>,
    /// Tip height and address the blocks were read for.
    blocks: Option<(u64, String, Kept)>,
    mempool: Option<Kept>,
    netmap: Option<Kept>,
}

/// What a request is for.
pub struct Ask<'a> {
    /// The node, for display: answers of another node are never mixed in.
    pub source: &'a str,
    /// The node's tip height, as last read.
    pub tip: Option<u64>,
    /// The address this wallet mines to, if any.
    pub mine: Option<&'a str>,
    pub range: &'a str,
    pub now: Instant,
}

fn age(k: Option<&Kept>, now: Instant) -> Value {
    k.map_or(Value::Null, |k| {
        json!(now.saturating_duration_since(k.at).as_secs())
    })
}

/// Fresh enough: asked for less than `every` ago.
fn fresh(k: Option<&Kept>, now: Instant, every: Duration) -> bool {
    k.is_some_and(|k| now.saturating_duration_since(k.at) < every)
}

/// The dashboard's data, asking `get` (a GET of the node's API, `None` when
/// it failed) only for what is not fresh.
pub fn build(cache: &mut Cache, ask: &Ask, get: &dyn Fn(&str) -> Option<Value>) -> Value {
    if cache.source != ask.source {
        *cache = Cache {
            source: ask.source.to_string(),
            ..Cache::default()
        };
    }
    let now = ask.now;
    let range = if range_ok(ask.range) {
        ask.range
    } else {
        "24h"
    };

    let at = cache.stats.iter().position(|(r, _)| r == range);
    if !fresh(at.map(|i| &cache.stats[i].1), now, STATS_EVERY)
        && let Some(v) = get(&format!("/v1/stats?range={range}"))
    {
        let kept = Kept {
            at: now,
            value: clean_stats(&v),
        };
        match at {
            Some(i) => cache.stats[i].1 = kept,
            None => cache.stats.push((range.to_string(), kept)),
        }
    }

    let mine = ask.mine.unwrap_or("").to_string();
    let stale_blocks = match (&cache.blocks, ask.tip) {
        (Some((tip, m, _)), Some(now_tip)) => *tip != now_tip || *m != mine,
        (Some((_, m, k)), None) => *m != mine || !fresh(Some(k), now, STATS_EVERY),
        (None, _) => true,
    };
    if stale_blocks && let Some(v) = get(&format!("/v1/blocks?limit={BLOCKS}")) {
        let value = clean_blocks(&v, ask.mine);
        let tip = value[0]["height"].as_u64().or(ask.tip).unwrap_or(0);
        cache.blocks = Some((tip, mine, Kept { at: now, value }));
    }

    if !fresh(cache.mempool.as_ref(), now, MEMPOOL_EVERY)
        && let Some(v) = get("/v1/mempool")
    {
        cache.mempool = Some(Kept {
            at: now,
            value: clean_mempool(&v),
        });
    }

    if !fresh(cache.netmap.as_ref(), now, NETMAP_EVERY)
        && let Some(v) = get("/v1/netmap")
    {
        cache.netmap = Some(Kept {
            at: now,
            value: crate::server::clean_netmap(&v),
        });
    }

    let stats = cache.stats.iter().find(|(r, _)| r == range).map(|(_, k)| k);
    let blocks = cache.blocks.as_ref().map(|(_, _, k)| k);
    json!({
        "available": true,
        "range": range,
        "stats": stats.map_or(Value::Null, |k| k.value.clone()),
        "blocks": blocks.map_or(Value::Null, |k| k.value.clone()),
        "mempool": cache.mempool.as_ref().map_or(Value::Null, |k| k.value.clone()),
        "netmap": cache.netmap.as_ref().map_or(Value::Null, |k| k.value.clone()),
        // Seconds since each part was read from the node.
        "age": {
            "stats": age(stats, now),
            "blocks": age(blocks, now),
            "mempool": age(cache.mempool.as_ref(), now),
            "netmap": age(cache.netmap.as_ref(), now),
        },
    })
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache::default()));

/// The dashboard of the running wallet. Blocking: it may read the node.
pub fn for_app(app: &App, range: &str) -> Value {
    let source = match app.source() {
        Ok(s) => s,
        Err(why) => return json!({"available": false, "why": why}),
    };
    let tip = app.chain.lock().info["height"].as_u64();
    // The address the running miner pays; else the one this wallet mines to.
    let mine = {
        let m = app.miner.view().address;
        if m.is_empty() {
            app.miner_account
                .lock()
                .as_ref()
                .and_then(|a| a["address"].as_str().map(String::from))
        } else {
            Some(m)
        }
    };
    let label = source.label();
    let ask = Ask {
        source: &label,
        tip,
        mine: mine.as_deref(),
        range,
        now: Instant::now(),
    };
    let get = |path: &str| source.get_json(path).ok();
    build(&mut CACHE.lock(), &ask, &get)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const ME: &str = "dqbq1me";

    fn node_blocks(tip: u64) -> Value {
        let blocks: Vec<Value> = (0..5)
            .map(|i| {
                let h = tip - i;
                json!({"height": h, "hash": "00", "time": 1_000 + h * 60 - (h % 2) * 15,
                       "difficulty": "200", "miner": if h.is_multiple_of(3) { ME } else { "dqbq1other" },
                       "txs": 1 + h % 2, "shares": 3, "size": 900, "fees": 0, "subsidy": 500_000_000u64})
            })
            .collect();
        json!({"blocks": blocks, "next": tip - 5})
    }

    #[test]
    fn blocks_carry_their_interval_and_whether_they_pay_this_wallet() {
        let b = clean_blocks(&node_blocks(12), Some(ME));
        let b = b.as_array().unwrap();
        assert_eq!(b.len(), 5);
        assert_eq!(b[0]["height"], 12);
        // 12 at 1720, 11 at 1645: 75 s; 11 after 10 (1600): 45 s.
        assert_eq!(b[0]["interval"], 75);
        assert_eq!(b[1]["interval"], 45);
        assert_eq!(
            b[4]["interval"],
            Value::Null,
            "the block before is not in the list"
        );
        assert_eq!(b[0]["mine"], true);
        assert_eq!(b[1]["mine"], false);
        assert_eq!(b[3]["mine"], true);
        // Without a mining address nothing is "yours", not even an empty match.
        let none = clean_blocks(&node_blocks(12), None);
        assert!(none.as_array().unwrap().iter().all(|x| x["mine"] == false));
        let empty = clean_blocks(
            &json!({"blocks": [{"height": 1, "time": 5, "miner": ""}]}),
            Some(""),
        );
        assert_eq!(empty[0]["mine"], false);
        // Entries without a height or time are dropped; a gap has no interval.
        let gap = json!({"blocks": [{"height": 9, "time": 900}, {"time": 1}, {"height": 7, "time": 700}]});
        let g = clean_blocks(&gap, None);
        assert_eq!(g.as_array().unwrap().len(), 2);
        assert_eq!(g[0]["interval"], Value::Null);
        assert_eq!(clean_blocks(&json!("junk"), None), json!([]));
    }

    #[test]
    fn stats_are_finite_numbers_oldest_first() {
        let v = json!({"range": "24h", "points": [
            {"height": 20, "time": 2_000, "difficulty": "116706586792", "hashrate": 3.3e9, "block_time": 28.5},
            {"height": 10, "time": 1_000, "difficulty": "x", "hashrate": -1.0, "block_time": null},
            {"height": 30},
        ]});
        let s = clean_stats(&v);
        assert_eq!(s["range"], "24h");
        let p = s["points"].as_array().unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0]["time"], 1_000);
        assert_eq!(p[0]["difficulty"], Value::Null);
        assert_eq!(p[0]["hashrate"], Value::Null);
        assert_eq!(p[1]["difficulty"], 116_706_586_792.0);
        assert_eq!(p[1]["block_time"], 28.5);
        assert_eq!(clean_stats(&json!({"range": "1y"}))["range"], Value::Null);
        let many: Vec<Value> = (0..400).map(|i| json!({"time": i})).collect();
        assert_eq!(
            clean_stats(&json!({"points": many}))["points"]
                .as_array()
                .unwrap()
                .len(),
            240
        );
    }

    #[test]
    fn the_mempool_is_passed_on_by_short_ids_newest_first() {
        let tx = |c: char, added: u64| json!({"txid": c.to_string().repeat(64), "fee": 1, "size": 400, "fee_per_kb": 2500, "added": added, "depth": 0});
        let v = json!({"count": 3, "bytes": 1200, "txs": [tx('a', 10), tx('B', 30), tx('c', 20), {"txid": "zz"}]});
        let m = clean_mempool(&v);
        assert_eq!(m["count"], 3);
        assert_eq!(m["bytes"], 1200);
        let r = m["recent"].as_array().unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r[0]["id"], "bbbbbbbbbbbbbbbb");
        assert_eq!(r[1]["id"], "cccccccccccccccc");
        let many: Vec<Value> = (0..100u64)
            .map(|i| json!({"txid": format!("{i:064x}"), "added": i}))
            .collect();
        assert_eq!(
            clean_mempool(&json!({"txs": many}))["recent"]
                .as_array()
                .unwrap()
                .len(),
            RECENT_TXS
        );
    }

    /// A node that answers from a table and counts what it was asked.
    struct FakeNode {
        tip: RefCell<u64>,
        asked: RefCell<Vec<String>>,
        down: RefCell<bool>,
    }

    impl FakeNode {
        fn get(&self, path: &str) -> Option<Value> {
            self.asked.borrow_mut().push(path.to_string());
            if *self.down.borrow() {
                return None;
            }
            let tip = *self.tip.borrow();
            Some(match path.split('?').next().unwrap() {
                "/v1/stats" => {
                    json!({"range": "24h", "points": [{"time": 1, "hashrate": 5.0, "difficulty": "200"}]})
                }
                "/v1/blocks" => node_blocks(tip),
                "/v1/mempool" => json!({"count": 0, "bytes": 0, "txs": []}),
                "/v1/netmap" => {
                    json!({"geography": "country", "nodes": [], "countries": [{"country": "FR", "lat": 46, "lon": 2, "nodes": 2}],
                                       "peer_countries": [{"country": "FR", "lat": 46, "lon": 2, "nodes": 1}]})
                }
                _ => return None,
            })
        }
        fn count(&self, prefix: &str) -> usize {
            self.asked
                .borrow()
                .iter()
                .filter(|p| p.starts_with(prefix))
                .count()
        }
    }

    #[test]
    fn the_node_is_asked_again_only_when_an_answer_is_old_or_the_tip_moved() {
        let node = FakeNode {
            tip: RefCell::new(12),
            asked: RefCell::default(),
            down: RefCell::new(false),
        };
        let get = |p: &str| node.get(p);
        let mut cache = Cache::default();
        let t0 = Instant::now();
        let ask = |now: Instant, tip: u64| Ask {
            source: "http://127.0.0.1:42701",
            tip: Some(tip),
            mine: Some(ME),
            range: "24h",
            now,
        };
        let v = build(&mut cache, &ask(t0, 12), &get);
        assert_eq!(v["available"], true);
        assert_eq!(v["blocks"][0]["height"], 12);
        assert_eq!(v["netmap"]["peer_countries"][0]["country"], "FR");
        assert_eq!(v["stats"]["points"][0]["difficulty"], 200.0);
        assert_eq!(v["age"]["stats"], 0);
        for p in ["/v1/stats", "/v1/blocks", "/v1/mempool", "/v1/netmap"] {
            assert_eq!(node.count(p), 1, "{p}");
        }
        // A second later: nothing is asked again.
        build(&mut cache, &ask(t0 + Duration::from_secs(1), 12), &get);
        assert_eq!(node.asked.borrow().len(), 4);
        // The mempool after its interval; the blocks once the tip moved.
        *node.tip.borrow_mut() = 13;
        let v = build(&mut cache, &ask(t0 + Duration::from_secs(3), 13), &get);
        assert_eq!(node.count("/v1/mempool"), 2);
        assert_eq!(node.count("/v1/blocks"), 2);
        assert_eq!(node.count("/v1/stats"), 1);
        assert_eq!(v["blocks"][0]["height"], 13);
        // The statistics and the map after theirs.
        build(
            &mut cache,
            &ask(t0 + STATS_EVERY + Duration::from_secs(1), 13),
            &get,
        );
        assert_eq!(node.count("/v1/stats"), 2);
        assert_eq!(node.count("/v1/netmap"), 2);
        // A node that stops answering: the last answers stay, with their age.
        *node.down.borrow_mut() = true;
        let later = t0 + STATS_EVERY * 3;
        let v = build(&mut cache, &ask(later, 14), &get);
        assert_eq!(v["blocks"][0]["height"], 13);
        assert_eq!(
            v["age"]["stats"],
            (STATS_EVERY * 2 - Duration::from_secs(1)).as_secs()
        );
        // Another node: nothing of the first one is shown.
        *node.down.borrow_mut() = false;
        let other = Ask {
            source: "https://node.example.org",
            ..ask(later, 14)
        };
        let v = build(&mut cache, &other, &get);
        assert_eq!(v["age"]["blocks"], 0);
        *node.down.borrow_mut() = true;
        let third = Ask {
            source: "https://third.example.org",
            ..ask(later, 14)
        };
        let v = build(&mut cache, &third, &get);
        assert!(v["blocks"].is_null() && v["stats"].is_null() && v["netmap"].is_null());
    }

    #[test]
    fn only_known_ranges_are_asked_for() {
        let asked = RefCell::new(Vec::new());
        let get = |p: &str| {
            asked.borrow_mut().push(p.to_string());
            None
        };
        let mut cache = Cache::default();
        let v = build(
            &mut cache,
            &Ask {
                source: "s",
                tip: None,
                mine: None,
                range: "1h&x=1",
                now: Instant::now(),
            },
            &get,
        );
        assert_eq!(v["range"], "24h");
        assert!(asked.borrow().iter().any(|p| p == "/v1/stats?range=24h"));
        assert!(range_ok("7d") && !range_ok("all"));
    }
}
