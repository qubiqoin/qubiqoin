//! A daemon restored from the recovery phrase finds everything the wallet
//! ever received (`docs/audit/2026-12-04-wallet-stack.md`, QBQ-W-2).
//!
//! The first daemon hands out thirty addresses in a row and is paid at the
//! 26th, the 18th, the 10th and the 3rd, in that order, in four different
//! blocks: every payment is beyond the keys a restored daemon holds at the
//! moment it scans that block (look-ahead 8). A daemon over a wallet file
//! made again from the same phrase, on an empty data directory, must still
//! end with the same coins: it is given more keys as it finds paid
//! addresses, and scans again from the wallet's birthday until a whole scan
//! ends with a full look-ahead of unpaid addresses.
//!
//! The real daemon binary against a real `qubiqoind` and the real miner on
//! a loopback devnet. One story is run once; the tests assert on what it
//! recorded. Logical ports 42780 to 42787, each a free port of its own
//! (`devnet::port`).

mod support;

use qubiqoin_core::emission::COIN;
use qubiqoin_crypto::kdf::Argon2Params;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::Duration;
use support::devnet::{Miner, Node, port_is_open, work_dir};
use support::{
    Checks, Customer, PASSWORD, Rpc, confirm, qubit, start_walletd, test_wallet, wait_synced,
    wait_until, walletd_args,
};

const P2P: u16 = 42780;
const NODE_API: u16 = 42781;
const RPC_1: u16 = 42785;
const RPC_2: u16 = 42786;
const RPC_3: u16 = 42787;

/// The real port of one of the logical ports above (`devnet::port`):
/// a free port of its own, so that tests running at the same time
/// never share one.
fn p(logical: u16) -> u16 {
    support::devnet::port(42780, logical)
}
/// TEST entropy byte of the hot wallet.
const HOT: u8 = 0xD1;
const OPTIONS: [&str; 4] = ["--keypool", "4", "--lookahead", "8"];

/// `(txid, vout, qubit)` of every payment the wallet received.
fn receives(rpc: &Rpc) -> BTreeSet<(String, u64, i64)> {
    rpc.must("listtransactions", json!(["*", 10_000]))
        .result()
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|t| t["category"] == "receive")
                .map(|t| {
                    (
                        t["txid"].as_str().unwrap_or_default().to_string(),
                        t["vout"].as_u64().unwrap_or(0),
                        qubit(&t["amount"]),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn coins(rpc: &Rpc) -> BTreeSet<(String, u64)> {
    rpc.must("listunspent", json!([]))
        .result()
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| {
                    (
                        t["txid"].as_str().unwrap_or_default().to_string(),
                        t["vout"].as_u64().unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn warnings(info: &Value) -> String {
    info["warnings"]
        .as_array()
        .map(|w| {
            w.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .unwrap_or_default()
}

fn run() -> Checks {
    let c = Checks::default();
    let work = work_dir("walletd-restore");
    let mut node = Node::start(&work, "node", p(P2P), p(NODE_API), &[]);
    let mut customer = Customer::new(0xD2, &node);
    let mut miner = Miner::start_pair(
        &work,
        "miner",
        &node.url(),
        &customer.mining[0],
        &customer.mining[1],
        3,
    );
    miner.mine_to(&node, 8);
    customer.earn(&mut miner, &node, 3 * COIN + COIN / 2);

    // ---- The daemon that is later lost ----
    let wallet_file = work.join("hot.qbq");
    let mut hot = test_wallet(HOT, 3);
    hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(hot);
    let datadir = work.join("d1");
    let args = walletd_args(&datadir, &wallet_file, &node.url(), p(RPC_1), &OPTIONS);
    let mut daemon = start_walletd(&work, "walletd-1", &args, p(RPC_1));
    let rpc = Rpc::with_cookie(p(RPC_1), &datadir);
    rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc, &node);
    let info = rpc.info();
    c.check(
        "keys: the key list reaches the look-ahead beyond the last paid address",
        info["lookahead"] == 8 && info["keypoolsize"] == 8,
        format!("keypoolsize {}", info["keypoolsize"]),
    );
    let addresses: Vec<String> = (0..30)
        .map(|i| {
            rpc.must("getnewaddress", json!([format!("customer-{i}")]))
                .str()
        })
        .collect();
    // Paid out of order, each in a block of its own.
    for (index, amount) in [
        (25usize, 50_000_000u64),
        (17, 60_000_000),
        (9, 70_000_000),
        (2, 80_000_000),
    ] {
        customer.deposit(&mut miner, &node, &[(&addresses[index], amount)]);
    }
    wait_synced(&rpc, &node);
    // A withdrawal, so that the wallet also holds change.
    let out = customer.new_address();
    let txid = rpc
        .must("sendtoaddress", json!([out.encode(), "0.30000000"]))
        .str();
    confirm(&mut miner, &node, &txid);
    wait_synced(&rpc, &node);
    let balance = rpc.balance();
    let (coins_1, receives_1) = (coins(&rpc), receives(&rpc));
    assert_eq!(receives_1.len(), 4, "four deposits");
    let info = rpc.info();
    c.check(
        "use: getwalletinfo reports how the addresses were used",
        info["addresses"]["handed_out"] == 30
            && info["addresses"]["paid_up_to"] == 26
            && info["addresses"]["longest_unpaid_run"] == 7
            && warnings(&info).is_empty()
            && info["first_scan"]["active"] == false,
        format!("{} / {}", info["addresses"], warnings(&info)),
    );

    // ---- Disaster recovery: the phrase and an empty data directory ----
    let restored_file = work.join("restored.qbq");
    let mut restored = test_wallet(HOT, 3);
    restored
        .save_as(&restored_file, PASSWORD, Argon2Params::TEST)
        .expect("restored wallet file");
    drop(restored);
    let datadir_2 = work.join("d2");
    let args_2 = walletd_args(&datadir_2, &restored_file, &node.url(), p(RPC_2), &OPTIONS);
    let mut daemon_2 = start_walletd(&work, "walletd-2", &args_2, p(RPC_2));
    let rpc_2 = Rpc::with_cookie(p(RPC_2), &datadir_2);
    rpc_2.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc_2, &node);
    let (coins_2, receives_2) = (coins(&rpc_2), receives(&rpc_2));
    c.check(
        "restore: a daemon over the phrase alone finds every deposit and every coin",
        rpc_2.balance() == balance && coins_2 == coins_1 && receives_2 == receives_1,
        format!(
            "balance {} against {}, {} coins against {}, {} deposits against {}",
            rpc_2.balance(),
            balance,
            coins_2.len(),
            coins_1.len(),
            receives_2.len(),
            receives_1.len()
        ),
    );
    let log_2 = std::fs::read_to_string(work.join("walletd-2.log")).unwrap_or_default();
    let repeats = log_2
        .matches("scanning the chain again from height 0")
        .count();
    c.check(
        "restore: it scanned again each time it was given keys that earlier blocks may have paid",
        repeats >= 2 && log_2.contains("the first scan of the chain is complete"),
        format!("{repeats} repeated scans"),
    );
    let since = rpc_2.must("listsinceblock", json!([]));
    let info_2 = rpc_2.info();
    c.check(
        "restore: nothing is reported as removed, and the scan is marked as finished",
        since.result()["removed"]
            .as_array()
            .is_some_and(Vec::is_empty)
            && info_2["first_scan"]["active"] == false
            && info_2["first_scan"]["waiting_for_keys"] == false
            && info_2["addresses"]["paid_up_to"] == 26,
        info_2["first_scan"].to_string(),
    );
    // The restored daemon spends what it found.
    let out_2 = customer.new_address();
    let txid = rpc_2
        .must("sendtoaddress", json!([out_2.encode(), "1.80000000"]))
        .str();
    confirm(&mut miner, &node, &txid);
    wait_synced(&rpc_2, &node);
    wait_synced(&rpc, &node);
    customer.sync();
    let balance = rpc.balance();
    c.check(
        "restore: the restored daemon spends what it found, and both daemons agree afterwards",
        customer.received_at(&out_2) == 180_000_000
            && rpc_2.balance() == balance
            && coins(&rpc_2) == coins(&rpc),
        format!("{} / {}", rpc_2.balance(), balance),
    );

    // ---- A first scan that runs out of keys while the wallet is locked ----
    let restored_file_3 = work.join("restored-3.qbq");
    let mut restored = test_wallet(HOT, 3);
    restored
        .save_as(&restored_file_3, PASSWORD, Argon2Params::TEST)
        .expect("restored wallet file");
    drop(restored);
    let datadir_3 = work.join("d3");
    let args_3 = walletd_args(
        &datadir_3,
        &restored_file_3,
        &node.url(),
        p(RPC_3),
        &OPTIONS,
    );
    let mut daemon_3 = start_walletd(&work, "walletd-3", &args_3, p(RPC_3));
    let rpc_3 = Rpc::with_cookie(p(RPC_3), &datadir_3);
    // Unlocked for one second: enough for the first key list.
    rpc_3.must("walletpassphrase", json!([PASSWORD, 1]));
    wait_until("the scan waits for keys", 120, || {
        let info = rpc_3.info();
        info["unlocked_until"] == 0
            && info["scanning"] == false
            && info["first_scan"]["waiting_for_keys"] == true
    });
    let info_3 = rpc_3.info();
    c.check(
        "locked: a first scan that needs more keys than it has says so and stays unfinished",
        info_3["first_scan"]["active"] == true
            && warnings(&info_3).contains("walletpassphrase")
            && info_3["addresses"]["paid_up_to"]
                .as_u64()
                .is_some_and(|n| n < 26)
            && receives(&rpc_3) != receives(&rpc),
        format!("{}, {}", info_3["addresses"], warnings(&info_3)),
    );
    rpc_3.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc_3, &node);
    c.check(
        "locked: after an unlock it finishes and has found everything",
        rpc_3.balance() == balance
            && coins(&rpc_3) == coins(&rpc)
            && receives(&rpc_3) == receives(&rpc)
            && rpc_3.info()["addresses"]["paid_up_to"] == 26,
        format!("{} / {}", rpc_3.balance(), balance),
    );

    // ---- rescanblockchain ----
    let cursor = rpc.must("listsinceblock", json!([])).result()["lastblock"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let lines = rpc
        .must("listtransactions", json!(["*", 10_000]))
        .result()
        .as_array()
        .map_or(0, Vec::len);
    let refused = rpc.call("rescanblockchain", json!([0, 5]));
    let above = rpc.call("rescanblockchain", json!([1_000_000]));
    c.check(
        "rescan: a stop height, and a start above the tip: -8",
        refused.code() == -8 && above.code() == -8,
        format!("{} / {}", refused.brief(), above.brief()),
    );
    let r = rpc.call("rescanblockchain", json!([]));
    c.check(
        "rescan: rescanblockchain answers at once with the range",
        r.ok() && r.result()["start_height"] == 0 && r.result()["stop_height"].is_u64(),
        r.brief(),
    );
    wait_synced(&rpc, &node);
    let since = rpc.must("listsinceblock", json!([cursor]));
    let lines_after = rpc
        .must("listtransactions", json!(["*", 10_000]))
        .result()
        .as_array()
        .map_or(0, Vec::len);
    c.check(
        "rescan: the scan ends with the same wallet, and nothing is reported as removed or new",
        rpc.balance() == balance
            && lines_after == lines
            && since.result()["removed"]
                .as_array()
                .is_some_and(Vec::is_empty)
            && since.result()["transactions"]
                .as_array()
                .is_some_and(Vec::is_empty),
        format!(
            "{lines} lines before, {lines_after} after; {}",
            since.brief()
        ),
    );

    // ---- More unpaid addresses in a row than the look-ahead ----
    for i in 30..42 {
        rpc.must("getnewaddress", json!([format!("customer-{i}")]));
    }
    let info = rpc.info();
    c.check(
        "use: more unpaid addresses in a row than the look-ahead is a warning",
        info["addresses"]["handed_out"] == 42
            && info["addresses"]["longest_unpaid_run"] == 16
            && warnings(&info).contains("16 addresses in a row"),
        format!("{} / {}", info["addresses"], warnings(&info)),
    );

    let exits = (daemon.stop(), daemon_2.stop(), daemon_3.stop());
    miner.stop();
    node.stop();
    std::thread::sleep(Duration::from_millis(300));
    c.check(
        "end: every daemon stopped in order and no port is left open",
        exits == (Some(0), Some(0), Some(0))
            && ![p(P2P), p(NODE_API), p(RPC_1), p(RPC_2), p(RPC_3)]
                .into_iter()
                .any(port_is_open),
        format!("{exits:?}"),
    );
    c
}

fn story() -> &'static Checks {
    static STORY: OnceLock<Checks> = OnceLock::new();
    STORY.get_or_init(run)
}

#[test]
fn a_daemon_restored_from_the_phrase_finds_deposits_paid_in_any_order() {
    story().assert_group("restore:");
}

#[test]
fn a_first_scan_waits_for_an_unlock_and_then_finishes() {
    story().assert_group("locked:");
}

#[test]
fn the_key_list_and_the_use_of_addresses_are_reported() {
    story().assert_group("keys:");
    story().assert_group("use:");
}

#[test]
fn rescanblockchain_scans_again_without_reporting_anything_removed() {
    story().assert_group("rescan:");
    story().assert_group("end:");
}
