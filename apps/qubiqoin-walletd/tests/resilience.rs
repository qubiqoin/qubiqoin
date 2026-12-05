//! What the daemon does when the way to its node fails, and what an
//! exchange's retry gets (`docs/audit/2026-12-04-wallet-stack.md`, QBQ-W-1,
//! QBQ-W-4, QBQ-W-5, QBQ-W-10, QBQ-W-13).
//!
//! The real daemon binary against a real `qubiqoind` and the real miner on
//! a loopback devnet, with a proxy between the daemon and its node that
//! can lose the answer to a submission, swallow a submission, refuse one,
//! or claim a fee. One story is run once; the tests assert on what it
//! recorded. Logical ports 42760 to 42765, each a free port of its own
//! (`devnet::port`).

mod support;

use qubiqoin_client::private_file::is_private;
use qubiqoin_core::emission::COIN;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::send::fee_for;
use serde_json::{Value, json};
use std::sync::OnceLock;
use std::time::Duration;
use support::devnet::{Miner, Node, port_is_open, work_dir};
use support::{
    Checks, Customer, FaultProxy, INFLATE_FEE, LOSE_SUBMIT, PASS, PASSWORD, REJECT_SUBMIT, Rpc,
    SWALLOW_SUBMIT, confirm, exact_amount, start_walletd, test_wallet, wait_synced, wait_until,
    walletd_args,
};

const P2P: u16 = 42760;
const NODE_API: u16 = 42761;
const PROXY: u16 = 42762;
const RPC: u16 = 42765;

/// The real port of one of the logical ports above (`devnet::port`):
/// a free port of its own, so that tests running at the same time
/// never share one.
fn p(logical: u16) -> u16 {
    support::devnet::port(42760, logical)
}

fn unconfirmed(rpc: &Rpc) -> usize {
    rpc.call("listtransactions", json!(["*", 1000]))
        .result()
        .as_array()
        .map_or(0, |a| {
            a.iter().filter(|t| t["confirmations"] == json!(0)).count()
        })
}

fn coins(rpc: &Rpc) -> Vec<Value> {
    rpc.call("listunspent", json!([]))
        .result()
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn run() -> Checks {
    let c = Checks::default();
    let work = work_dir("walletd-resilience");
    let mut node = Node::start(&work, "node", p(P2P), p(NODE_API), &[]);
    let proxy = FaultProxy::start(p(PROXY), p(NODE_API));
    let proxy_url = format!("http://127.0.0.1:{}", p(PROXY));

    let wallet_file = work.join("hot.qbq");
    let mut hot = test_wallet(0xC1, 3);
    // `qubiqoin-wallet-cli new` shows the first address of a new wallet;
    // whoever made the wallet may have given it to someone.
    let shown_by_new = hot.new_address(None).expect("address").encode();
    hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(hot);

    let mut customer = Customer::new(0xC2, &node);
    let mut miner = Miner::start_pair(
        &work,
        "miner",
        &node.url(),
        &customer.mining[0],
        &customer.mining[1],
        3,
    );
    miner.mine_to(&node, 8);
    customer.earn(&mut miner, &node, 5 * COIN);

    let backups = work.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    let datadir = work.join("d");
    let args = walletd_args(
        &datadir,
        &wallet_file,
        &proxy_url,
        p(RPC),
        &[
            "--keypool",
            "6",
            "--lookahead",
            "0",
            "--backupdir",
            &backups.to_string_lossy(),
        ],
    );
    let mut daemon = start_walletd(&work, "walletd", &args, p(RPC));
    let rpc = Rpc::with_cookie(p(RPC), &datadir);
    rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc, &node);

    // Four coins of 1 QBQ.
    let addresses: Vec<String> = (0..4)
        .map(|i| {
            rpc.must("getnewaddress", json!([format!("coin-{i}")]))
                .str()
        })
        .collect();
    c.check(
        "addresses: the daemon does not hand out the address the wallet file records as handed out",
        !addresses.contains(&shown_by_new)
            && addresses
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == 4,
        format!("{addresses:?}"),
    );
    let outs: Vec<(&str, u64)> = addresses.iter().map(|a| (a.as_str(), COIN)).collect();
    customer.deposit(&mut miner, &node, &outs);
    wait_synced(&rpc, &node);
    assert_eq!(rpc.balance(), 4 * COIN, "the deposits arrived");

    // ---- The answer to a submission is lost; nobody can be asked ----
    let to1 = customer.new_address();
    let params1 = json!([
        to1.encode(),
        "0.20000000",
        "TEST lost answer",
        "",
        false,
        "w-1"
    ]);
    let before = rpc.balance();
    let accepted = proxy.accepted();
    proxy.set(LOSE_SUBMIT);
    let r = rpc.call("sendtoaddress", params1.clone());
    let t1 = r.str();
    c.check(
        "lost: sendtoaddress answers with the transaction id",
        r.ok() && t1.len() == 64,
        r.brief(),
    );
    c.check(
        "lost: the node had taken the transaction",
        proxy.accepted() == accepted + 1,
        proxy.accepted(),
    );
    let g = rpc.call("gettransaction", json!([t1]));
    c.check(
        "lost: gettransaction says that no node confirmed it: broadcast unknown",
        g.result()["broadcast"] == "unknown"
            && g.result()["broadcast_detail"].is_string()
            && g.result()["confirmations"] == 0,
        g.brief(),
    );
    let fee1 = exact_amount(&g.text, "fee").unwrap_or(0);
    c.check(
        "lost: the coins of the transaction stay reserved",
        fee1 > 0 && rpc.balance() == before - 20_000_000 - fee1,
        format!("{} -> {}", before, rpc.balance()),
    );
    let info = rpc.info();
    c.check(
        "lost: getwalletinfo counts the transaction and warns",
        info["unbroadcast"] == 1
            && info["warnings"].as_array().is_some_and(|w| {
                w.iter().any(|x| {
                    x.as_str()
                        .is_some_and(|t| t.contains("not known to be with a node"))
                })
            }),
        info["warnings"].to_string(),
    );
    // What an exchange does that got no usable answer: it asks again.
    let again = rpc.call("sendtoaddress", params1.clone());
    c.check(
        "lost: a retry with the same request id returns the same transaction and builds nothing",
        again.ok()
            && again.str() == t1
            && proxy.accepted() == accepted + 1
            && rpc.balance() == before - 20_000_000 - fee1
            && unconfirmed(&rpc) == 1,
        again.brief(),
    );
    let other = rpc.call(
        "sendtoaddress",
        json!([to1.encode(), "0.30000000", "", "", false, "w-1"]),
    );
    c.check(
        "lost: the same request id for another amount: -8",
        other.code() == -8,
        other.brief(),
    );
    let bad = rpc.call(
        "sendtoaddress",
        json!([to1.encode(), "0.30000000", "", "", false, "with a space"]),
    );
    c.check(
        "lost: a malformed request id: -8",
        bad.code() == -8,
        bad.brief(),
    );
    proxy.set(PASS);
    wait_until(
        "the daemon learns that the node has the transaction",
        40,
        || rpc.call("gettransaction", json!([t1])).result()["broadcast"] == "accepted",
    );
    c.check(
        "lost: once the node can be asked the transaction is recorded as accepted, without a second submission",
        proxy.accepted() == accepted + 1 && rpc.info()["unbroadcast"] == 0,
        proxy.accepted(),
    );
    confirm(&mut miner, &node, &t1);
    wait_synced(&rpc, &node);
    customer.sync();
    c.check(
        "lost: the customer was paid exactly once",
        customer.received_at(&to1) == 20_000_000,
        customer.received_at(&to1),
    );
    let after = rpc.call("sendtoaddress", params1);
    c.check(
        "lost: after the confirmation the same request id still returns that transaction",
        after.str() == t1 && unconfirmed(&rpc) == 0,
        after.brief(),
    );

    // ---- The node refuses the transaction by a rule ----
    let to2 = customer.new_address();
    let params2 = json!([to2.encode(), "0.30000000", "", "", false, "w-2"]);
    let before = rpc.balance();
    let coins_before = coins(&rpc).len();
    let accepted = proxy.accepted();
    proxy.set(REJECT_SUBMIT);
    let r = rpc.call("sendtoaddress", params2.clone());
    proxy.set(PASS);
    c.check(
        "refused: an explicit refusal by the node is an error with its rule: -26",
        r.code() == -26 && r.message().contains("fee_too_low"),
        r.brief(),
    );
    let now = coins(&rpc);
    c.check(
        "refused: nothing is recorded and the coins are free",
        rpc.balance() == before
            && now.len() == coins_before
            && now.iter().all(|x| x["spendable"] == json!(true))
            && unconfirmed(&rpc) == 0,
        format!("{} coins, balance {}", now.len(), rpc.balance()),
    );
    let r = rpc.call("sendtoaddress", params2);
    let t2 = r.str();
    c.check(
        "refused: the retry with the same request id pays",
        r.ok() && proxy.accepted() == accepted + 1,
        r.brief(),
    );
    confirm(&mut miner, &node, &t2);
    wait_synced(&rpc, &node);

    // A refusal is not taken on trust: the next payment, without a request
    // id, spends a coin of the refused transaction (a node that said
    // "refused" may relay it anyway).
    let to2b = customer.new_address();
    proxy.set(REJECT_SUBMIT);
    let refused = rpc.call("sendtoaddress", json!([to2b.encode(), "0.20000000"]));
    proxy.set(PASS);
    let ledger: Value = std::fs::read_to_string(datadir.join("ledger.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let released: Vec<String> = ledger["released"]
        .as_object()
        .map(|m| {
            m.values()
                .flat_map(|v| v.as_array().cloned().unwrap_or_default())
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let next = rpc.call("sendtoaddress", json!([to2b.encode(), "0.10000000"]));
    let next_inputs: Vec<String> = rpc
        .inputs_of(&next.str())
        .iter()
        .map(|i| format!("{}:{}", hex::encode(i.txid), i.index))
        .collect();
    c.check(
        "refused: the next payment without a request id spends a coin of the refused transaction",
        refused.code() == -26
            && next.ok()
            && !released.is_empty()
            && next_inputs.iter().any(|i| released.contains(i)),
        format!("{} / {released:?} / {next_inputs:?}", refused.brief()),
    );
    confirm(&mut miner, &node, &next.str());
    wait_synced(&rpc, &node);

    // ---- No node got the transaction: abandon it, and retry ----
    let to3 = customer.new_address();
    let params3 = json!([to3.encode(), "0.40000000", "", "", false, "w-3"]);
    let before = rpc.balance();
    proxy.set(SWALLOW_SUBMIT);
    let r = rpc.call("sendtoaddress", params3.clone());
    let t3 = r.str();
    let inputs3 = rpc.inputs_of(&t3);
    c.check(
        "abandon: a send whose transaction reached no node still answers with its id, as unknown",
        r.ok()
            && !inputs3.is_empty()
            && rpc.call("gettransaction", json!([t3])).result()["broadcast"] == "unknown",
        r.brief(),
    );
    let r = rpc.call("abandontransaction", json!([t3]));
    c.check(
        "abandon: a transaction no node knows can be abandoned",
        r.ok() && r.result().is_null(),
        r.brief(),
    );
    let gone = rpc.call("gettransaction", json!([t3]));
    c.check(
        "abandon: its coins are free again and the wallet has forgotten it",
        rpc.balance() == before && gone.code() == -5 && unconfirmed(&rpc) == 0,
        format!("{} / {}", rpc.balance(), gone.brief()),
    );
    let twice = rpc.call("abandontransaction", json!([t3]));
    c.check(
        "abandon: abandoning it twice: -5",
        twice.code() == -5,
        twice.brief(),
    );
    proxy.set(PASS);
    // A coin that fits the payment better than the coin the abandoned
    // transaction spent: an ordinary send would take it.
    let fit = rpc.must("getnewaddress", json!(["fits"])).str();
    customer.deposit(&mut miner, &node, &[(&fit, 41_000_000)]);
    wait_synced(&rpc, &node);
    let fitting: Vec<(String, u64)> = coins(&rpc)
        .iter()
        .filter(|x| x["address"] == fit.as_str())
        .map(|x| {
            (
                x["txid"].as_str().unwrap_or_default().to_string(),
                x["vout"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    let r = rpc.call("sendtoaddress", params3);
    let t3b = r.str();
    let inputs3b = rpc.inputs_of(&t3b);
    c.check(
        "abandon: the retry with the same request id spends a coin of the abandoned transaction",
        r.ok() && t3b != t3 && inputs3b.iter().any(|i| inputs3.contains(i)),
        format!("{inputs3:?} / {inputs3b:?}"),
    );
    let stays = rpc.call("abandontransaction", json!([t3b]));
    c.check(
        "abandon: a transaction a node has in its pool cannot be abandoned: -5",
        stays.code() == -5 && stays.message().contains("pool"),
        stays.brief(),
    );
    let control_to = customer.new_address();
    let r = rpc.call("sendtoaddress", json!([control_to.encode(), "0.40000000"]));
    let control = rpc.inputs_of(&r.str());
    c.check(
        "abandon: (control) a send without a request id takes the coin that fits best",
        r.ok()
            && control.len() == 1
            && fitting.iter().any(|(txid, vout)| {
                hex::encode(control[0].txid) == *txid && u64::from(control[0].index) == *vout
            }),
        format!("{control:?} / {fitting:?}"),
    );
    confirm(&mut miner, &node, &t3b);
    confirm(&mut miner, &node, &r.str());
    wait_synced(&rpc, &node);
    customer.sync();
    c.check(
        "abandon: the customer was paid exactly once",
        customer.received_at(&to3) == 40_000_000,
        customer.received_at(&to3),
    );

    // ---- A stuck transaction is replaced with a higher fee ----
    let to4 = customer.new_address();
    let params4 = json!([to4.encode(), "0.25000000", "", "", false, "w-4"]);
    let t4 = rpc.must("sendtoaddress", params4.clone()).str();
    let bumped = rpc.call("bumpfee", json!([t4]));
    let t5 = bumped.result()["txid"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (orig, fee) = (
        exact_amount(&bumped.text, "origfee").unwrap_or(0),
        exact_amount(&bumped.text, "fee").unwrap_or(0),
    );
    c.check(
        "bumpfee: returns the replacement with a higher fee",
        bumped.ok() && t5.len() == 64 && t5 != t4 && orig > 0 && fee > orig,
        bumped.brief(),
    );
    let pool: Vec<String> = node
        .client()
        .mempool()
        .expect("mempool")
        .txs
        .iter()
        .map(|t| hex::encode(t.txid))
        .collect();
    c.check(
        "bumpfee: the node's pool holds the replacement and not the original",
        pool.contains(&t5) && !pool.contains(&t4),
        format!("{pool:?}"),
    );
    let old = rpc.call("gettransaction", json!([t4]));
    c.check(
        "bumpfee: the original is shown as replaced (negative confirmations)",
        old.result()["confirmations"]
            .as_i64()
            .is_some_and(|n| n < 0),
        old.brief(),
    );
    let same = rpc.call("sendtoaddress", params4);
    c.check(
        "bumpfee: the request id of the original now returns the replacement",
        same.ok() && same.str() == t5,
        same.brief(),
    );
    let none = rpc.call("bumpfee", json!([t4]));
    c.check(
        "bumpfee: a transaction that is not unconfirmed: -5",
        none.code() == -5,
        none.brief(),
    );
    confirm(&mut miner, &node, &t5);
    wait_synced(&rpc, &node);
    customer.sync();
    c.check(
        "bumpfee: the customer was paid exactly once",
        customer.received_at(&to4) == 25_000_000,
        customer.received_at(&to4),
    );

    // ---- A node names the fee ----
    let to5 = customer.new_address();
    proxy.set(INFLATE_FEE);
    let r = rpc.call("sendtoaddress", json!([to5.encode(), "0.10000000"]));
    c.check(
        "fee: an estimate above maxfeerate fails the send instead of being paid: -4",
        r.code() == -4 && r.message().contains("maxfeerate"),
        r.brief(),
    );
    rpc.must("settxfee", json!(["0.00002000"]));
    let r = rpc.call("sendtoaddress", json!([to5.encode(), "0.10000000"]));
    proxy.set(PASS);
    let g = rpc.call("gettransaction", json!([r.str()]));
    let (fee, size) = (
        exact_amount(&g.text, "fee").unwrap_or(0),
        g.result()["size"].as_u64().unwrap_or(0),
    );
    c.check(
        "fee: with settxfee the daemon pays that rate, whatever the node claims",
        r.ok() && size > 0 && fee == fee_for(size as usize, 2_000),
        format!("fee {fee}, size {size}"),
    );
    let high = rpc.call("settxfee", json!(["0.00020000"]));
    let low = rpc.call("settxfee", json!(["0.00000999"]));
    c.check(
        "fee: settxfee above maxfeerate, and below the relay minimum: -8",
        high.code() == -8 && low.code() == -8,
        format!("{} / {}", high.brief(), low.brief()),
    );
    rpc.must("settxfee", json!([0]));
    c.check(
        "fee: getwalletinfo shows maxfeerate",
        rpc.must("getwalletinfo", json!([]))
            .text
            .contains("\"maxfeerate\":0.00010000"),
        "",
    );
    confirm(&mut miner, &node, &r.str());
    wait_synced(&rpc, &node);

    // ---- Three callers with one request id at the same moment ----
    let to6 = customer.new_address();
    let accepted = proxy.accepted();
    let callers: Vec<_> = (0..3)
        .map(|_| {
            let (rpc, to) = (rpc.clone(), to6.encode());
            std::thread::spawn(move || {
                for _ in 0..600 {
                    let r = rpc.call(
                        "sendtoaddress",
                        json!([to, "0.15000000", "", "", false, "w-6"]),
                    );
                    if r.ok() {
                        return r.str();
                    }
                    // "is being worked on": ask again.
                    assert_eq!(r.code(), -4, "{}", r.text);
                    std::thread::sleep(Duration::from_millis(100));
                }
                panic!("the send never finished");
            })
        })
        .collect();
    let ids: Vec<String> = callers.into_iter().map(|h| h.join().unwrap()).collect();
    c.check(
        "request id: three callers at once get one transaction",
        ids.iter().all(|i| i.len() == 64 && *i == ids[0]) && proxy.accepted() == accepted + 1,
        format!("{ids:?}, {} submissions", proxy.accepted() - accepted),
    );
    confirm(&mut miner, &node, &ids[0]);
    wait_synced(&rpc, &node);
    customer.sync();
    c.check(
        "request id: the customer was paid exactly once",
        customer.received_at(&to6) == 15_000_000,
        customer.received_at(&to6),
    );

    // ---- Backups go into the backup directory and nowhere else ----
    let outside = work.join("outside.qbq");
    let r1 = rpc.call("backupwallet", json!([outside.to_string_lossy()]));
    let r2 = rpc.call("backupwallet", json!(["../escape.qbq"]));
    let r3 = rpc.call("backupwallet", json!(["sub/b.qbq"]));
    c.check(
        "backup: with backupdir a path is refused: -8",
        r1.code() == -8 && r2.code() == -8 && r3.code() == -8 && !outside.exists(),
        format!("{} / {} / {}", r1.brief(), r2.brief(), r3.brief()),
    );
    let neighbour = backups.join("b1.qbq.tmp");
    std::fs::write(&neighbour, b"somebody else's file").unwrap();
    let r = rpc.call("backupwallet", json!(["b1.qbq"]));
    let written = backups.join("b1.qbq");
    c.check(
        "backup: a file name is written inside the backup directory, for its owner only, and nothing else is touched",
        r.ok()
            && written.is_file()
            && is_private(&written)
            && std::fs::read(&neighbour).ok().as_deref() == Some(&b"somebody else's file"[..])
            && std::fs::read_dir(&backups).unwrap().count() == 2,
        r.brief(),
    );
    let r = rpc.call("backupwallet", json!(["b1.qbq"]));
    c.check(
        "backup: never over an existing file: -4",
        r.code() == -4,
        r.brief(),
    );

    // ---- Files ----
    let mut files = vec![wallet_file.clone()];
    for name in [".cookie", "state.key", "wallet-state.qbq", "ledger.json"] {
        files.push(datadir.join(name));
    }
    let open: Vec<String> = files
        .iter()
        .filter(|f| !is_private(f))
        .map(|f| f.display().to_string())
        .collect();
    c.check(
        "files: the wallet file, the state, the ledger, the key and the cookie are readable by their owner only",
        open.is_empty(),
        open.join(", "),
    );
    let leftovers: Vec<String> = std::fs::read_dir(&datadir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    c.check(
        "files: the data directory is locked and holds no temporary file",
        datadir.join(".lock").is_file() && leftovers.is_empty(),
        leftovers.join(", "),
    );

    // ---- Addresses the daemon handed out are recorded in the wallet file ----
    let mut handed_out: Vec<String> = addresses.clone();
    handed_out.push(fit.clone());
    handed_out.push(rpc.must("getnewaddress", json!(["last"])).str());
    rpc.must("keypoolrefill", json!([]));
    let mut file = qubiqoin_wallet_core::Wallet::open(&wallet_file, PASSWORD, None)
        .expect("the wallet file opens");
    let next = file.new_address(None).map(|a| a.encode());
    c.check(
        "addresses: another program that opens the wallet file is not given an address the daemon handed out",
        next.as_ref().is_ok_and(|a| !handed_out.contains(a) && *a != shown_by_new),
        format!("{next:?}"),
    );
    drop(file);

    // ---- The end ----
    let exit = daemon.stop();
    miner.stop();
    node.stop();
    drop(proxy);
    std::thread::sleep(Duration::from_millis(300));
    let log = std::fs::read_to_string(work.join("walletd.log")).unwrap_or_default();
    c.check(
        "end: the daemon stopped in order, no port is left open, and its log says what happened without the password",
        exit == Some(0)
            && ![p(P2P), p(NODE_API), p(PROXY), p(RPC)].into_iter().any(port_is_open)
            && log.contains("no node said whether it took it")
            && !log.contains(PASSWORD),
        format!("exit {exit:?}"),
    );
    c
}

fn story() -> &'static Checks {
    static STORY: OnceLock<Checks> = OnceLock::new();
    STORY.get_or_init(run)
}

#[test]
fn a_lost_answer_is_not_a_failed_send_and_a_retry_does_not_pay_twice() {
    story().assert_group("lost:");
}

#[test]
fn an_explicit_refusal_frees_the_coins() {
    story().assert_group("refused:");
}

#[test]
fn an_abandoned_transaction_and_its_retry_cannot_both_be_confirmed() {
    story().assert_group("abandon:");
}

#[test]
fn a_stuck_transaction_is_replaced_with_a_higher_fee() {
    story().assert_group("bumpfee:");
}

#[test]
fn a_node_does_not_name_the_fee() {
    story().assert_group("fee:");
}

#[test]
fn an_address_is_handed_out_once() {
    story().assert_group("addresses:");
}

#[test]
fn one_request_id_is_one_transaction() {
    story().assert_group("request id:");
}

#[test]
fn backups_stay_in_the_backup_directory() {
    story().assert_group("backup:");
}

#[test]
fn files_are_private_and_the_daemon_stops_in_order() {
    story().assert_group("files:");
    story().assert_group("end:");
}
