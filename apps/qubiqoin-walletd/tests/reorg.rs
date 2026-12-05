//! `listsinceblock` and its `removed` array across a real reorganisation
//! of more than three blocks, with two nodes
//! (`docs/audit/2026-12-04-wallet-stack.md`, section 3, "not reviewed":
//! reorganisations end to end).
//!
//! Two real `qubiqoind` nodes follow one chain; the daemon follows node A.
//! Node B is stopped. On node A's branch the wallet sends a withdrawal,
//! receives a deposit and is paid a mining reward, which it holds as
//! immature when the branch ends (four blocks or more above the fork).
//! Node A is stopped, node B alone mines a branch with more work that
//! contains none of the three, and node A is started again with node B as
//! its peer. The daemon must report all three in `removed`, keep the
//! withdrawal (the same transaction, unconfirmed again and handed to the
//! node again), see it confirmed in the new chain exactly once, and treat
//! the reward as gone for good.
//!
//! The real binaries on a loopback devnet. One story is run once; the
//! tests assert on what it recorded. Logical ports 42770 to 42775, each a
//! free port of its own (`devnet::port`).

mod support;

use qubiqoin_client::TxStatus;
use qubiqoin_core::emission::COIN;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_crypto::kdf::Argon2Params;
use serde_json::{Value, json};
use std::sync::OnceLock;
use std::time::Duration;
use support::devnet::{Miner, Node, port_is_open, wait_agree, work_dir};
use support::{
    Checks, Customer, PASSWORD, Rpc, confirm, exact_amount, qubit, start_walletd, test_wallet,
    wait_synced, wait_until, walletd_args,
};

const A_P2P: u16 = 42770;
const A_API: u16 = 42771;
const B_P2P: u16 = 42772;
const B_API: u16 = 42773;
const RPC: u16 = 42775;

/// The real port of one of the logical ports above (`devnet::port`):
/// a free port of its own, so that tests running at the same time
/// never share one.
fn p(logical: u16) -> u16 {
    support::devnet::port(42770, logical)
}

fn id(txid: &str) -> [u8; 32] {
    hex::decode(txid).expect("txid").try_into().expect("txid")
}

fn lines(rpc: &Rpc) -> Vec<Value> {
    rpc.must("listtransactions", json!(["*", 10_000]))
        .result()
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn status(node: &Node, txid: &str) -> Option<TxStatus> {
    node.client().tx(&id(txid)).ok().flatten().map(|t| t.status)
}

fn run() -> Checks {
    let c = Checks::default();
    let work = work_dir("walletd-reorg");
    let mut a = Node::start(&work, "node-a", p(A_P2P), p(A_API), &[]);
    let mut b = Node::start(&work, "node-b", p(B_P2P), p(B_API), &[p(A_P2P)]);
    let mut customer = Customer::new(0xE2, &a);
    let mut miner_a = Miner::start_pair(
        &work,
        "miner-a",
        &a.url(),
        &customer.mining[0],
        &customer.mining[1],
        3,
    );
    miner_a.mine_to(&a, 8);
    customer.earn(&mut miner_a, &a, 4 * COIN);

    let wallet_file = work.join("hot.qbq");
    let mut hot = test_wallet(0xE1, 3);
    hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(hot);
    let datadir = work.join("d");
    let args = walletd_args(
        &datadir,
        &wallet_file,
        &a.url(),
        p(RPC),
        &["--keypool", "6", "--lookahead", "0"],
    );
    let mut daemon = start_walletd(&work, "walletd", &args, p(RPC));
    let rpc = Rpc::with_cookie(p(RPC), &datadir);
    rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc, &a);
    let deposit_1 = rpc.must("getnewaddress", json!(["before the fork"])).str();
    let deposit_2 = rpc.must("getnewaddress", json!(["on the branch"])).str();
    let mining = rpc.must("getnewaddress", json!(["mining"])).str();

    // ---- The common history: one deposit ----
    customer.deposit(&mut miner_a, &a, &[(&deposit_1, 2 * COIN)]);
    wait_synced(&rpc, &a);
    assert!(
        wait_agree(&[&a, &b], Duration::from_secs(180)),
        "the two nodes agree before they are separated"
    );
    let (fork_height, fork_hash) = a.tip();
    assert_eq!(rpc.balance(), 2 * COIN);

    // ---- Node B is cut off. Node A's branch ----
    b.stop();
    let paid_to = customer.new_address();
    let withdrawal_params = json!([paid_to.encode(), "0.50000000", "", "", false, "reorg-w1"]);
    let withdrawal = rpc.must("sendtoaddress", withdrawal_params.clone()).str();
    let deposit = customer.pay(&[(&deposit_2, 70_000_000)]);
    // From here the blocks of this branch credit the wallet's own mining
    // address. A reward is immature for exactly one block on devnet
    // (maturity 2): mine one block at a time until the tip is that block.
    let mut miner_hot = Miner::start(&work, "miner-hot", &a.url(), &mining, 3);
    let mut reward: Option<Value> = None;
    for _ in 0..80 {
        miner_hot.mine(&a, 1);
        wait_synced(&rpc, &a);
        reward = lines(&rpc)
            .into_iter()
            .find(|t| t["category"] == "immature");
        if reward.is_some()
            && a.height() >= fork_height + 4
            && status(&a, &withdrawal) == Some(TxStatus::Confirmed)
            && status(&a, &deposit) == Some(TxStatus::Confirmed)
        {
            break;
        }
    }
    miner_hot.stop();
    let reward = reward.expect("the branch ends with an immature reward of the wallet");
    let reward_txid = reward["txid"].as_str().unwrap_or_default().to_string();
    let reward_vout = reward["vout"].as_u64().unwrap_or(0) as u32;
    let reward_amount = qubit(&reward["amount"]);
    let (branch_height, branch_tip) = a.tip();
    let branch_work = a
        .client()
        .header_at(branch_height)
        .expect("header")
        .expect("header")
        .work;
    let cursor = rpc.must("listsinceblock", json!([])).result()["lastblock"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let sent = rpc.must("gettransaction", json!([withdrawal]));
    let fee = exact_amount(&sent.text, "fee").unwrap_or(0);
    let old_block = sent.result()["blockhash"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let balances = rpc.must("getbalances", json!([]));
    c.check(
        "before: on node A's branch the withdrawal is confirmed, the deposit credited and the reward immature",
        cursor == hex::encode(branch_tip)
            && sent.result()["confirmations"].as_i64().is_some_and(|n| n >= 1)
            && lines(&rpc).iter().any(|t| {
                t["txid"] == deposit.as_str()
                    && t["category"] == "receive"
                    && t["confirmations"].as_i64().is_some_and(|n| n >= 1)
            })
            && reward_amount > 0
            && qubit(&balances.result()["mine"]["immature"]) >= reward_amount,
        format!(
            "branch of {} blocks, reward {reward_amount} qubit",
            branch_height - fork_height
        ),
    );

    // ---- Node A leaves; node B alone builds a branch with more work ----
    a.stop();
    let mut b = Node::start(&work, "node-b", p(B_P2P), p(B_API), &[]);
    assert_eq!(b.tip(), (fork_height, fork_hash), "node B is at the fork");
    let mut miner_b = Miner::start_pair(
        &work,
        "miner-b",
        &b.url(),
        &customer.mining[0],
        &customer.mining[1],
        3,
    );
    // A chain wins by work, not by length.
    let mut work_b;
    loop {
        let h = b.height();
        work_b = b
            .client()
            .header_at(h)
            .expect("header")
            .expect("header")
            .work;
        if work_b > branch_work && h > branch_height {
            break;
        }
        miner_b.mine(&b, 1);
    }
    miner_b.stop();
    let (new_height, new_tip) = b.tip();

    // ---- The nodes are joined again ----
    let mut a = Node::start(&work, "node-a", p(A_P2P), p(A_API), &[p(B_P2P)]);
    let agreed = wait_agree(&[&a, &b], Duration::from_secs(600));
    let depth = branch_height - fork_height;
    c.check(
        "reorg: node A abandons its branch of four or more blocks for node B's heavier one",
        agreed && a.tip() == (new_height, new_tip) && depth >= 4,
        format!(
            "{depth} blocks (work {branch_work}) abandoned for {} blocks (work {work_b}); node A at {}, node B at {}",
            new_height - fork_height,
            a.height(),
            b.height()
        ),
    );
    wait_synced(&rpc, &a);

    // ---- What the exchange's next poll gets ----
    let poll = rpc.must("listsinceblock", json!([cursor]));
    let removed: Vec<Value> = poll.result()["removed"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let in_removed = |txid: &str, category: &str| {
        removed
            .iter()
            .any(|t| t["txid"] == txid && t["category"] == category)
    };
    c.check(
        "removed: the wallet's own withdrawal is in removed",
        in_removed(&withdrawal, "send"),
        poll.brief(),
    );
    c.check(
        "removed: the deposit of the abandoned branch is in removed",
        in_removed(&deposit, "receive"),
        removed.len(),
    );
    c.check(
        "removed: the reward the wallet held as immature is in removed, as orphan",
        in_removed(&reward_txid, "orphan"),
        removed.len(),
    );
    let log = std::fs::read_to_string(work.join("walletd.log")).unwrap_or_default();
    c.check(
        "removed: the daemon went back to the fork",
        log.contains(&format!(
            "reorganisation: the wallet went back to height {fork_height}"
        )),
        fork_height,
    );

    // ---- The withdrawal: the same transaction, unconfirmed again ----
    wait_until("the withdrawal is with node A again", 90, || {
        rpc.call("gettransaction", json!([withdrawal])).result()["broadcast"] == "accepted"
            && status(&a, &withdrawal) == Some(TxStatus::Mempool)
    });
    let g = rpc.must("gettransaction", json!([withdrawal]));
    let unconfirmed = lines(&rpc)
        .iter()
        .filter(|t| t["confirmations"] == 0 && t["category"] == "send")
        .count();
    c.check(
        "withdrawal: it is unconfirmed again and node A has it in its pool again",
        g.result()["confirmations"] == 0 && unconfirmed == 1,
        g.brief(),
    );
    let again = rpc.call("sendtoaddress", withdrawal_params.clone());
    c.check(
        "withdrawal: a retry with its request id returns it and builds nothing",
        again.ok()
            && again.str() == withdrawal
            && lines(&rpc)
                .iter()
                .filter(|t| t["confirmations"] == 0 && t["category"] == "send")
                .count()
                == 1,
        again.brief(),
    );
    c.check(
        "balance: after the reorganisation it is the common history less the pending withdrawal",
        rpc.balance() == 2 * COIN - 50_000_000 - fee,
        rpc.balance(),
    );

    // ---- The reward of the abandoned branch ----
    let g = rpc.must("gettransaction", json!([reward_txid]));
    let balances = rpc.must("getbalances", json!([]));
    let listed = rpc
        .must("listunspent", json!([0]))
        .result()
        .as_array()
        .is_some_and(|coins| coins.iter().any(|x| x["txid"] == reward_txid.as_str()));
    c.check(
        "reward: the reward of the abandoned branch is an orphan, in no balance and no list of coins",
        g.result()["details"][0]["category"] == "orphan"
            && g.result()["confirmations"] == 0
            && g.result()["generated"] == true
            && qubit(&balances.result()["mine"]["immature"]) == 0
            && !listed,
        g.brief(),
    );

    // ---- The new chain goes on ----
    customer.sync();
    customer.wallet.rebroadcast(&customer.chain);
    confirm(&mut miner_a, &a, &withdrawal);
    if status(&a, &deposit) != Some(TxStatus::Confirmed) {
        confirm(&mut miner_a, &a, &deposit);
    }
    miner_a.mine(&a, 3);
    wait_synced(&rpc, &a);
    customer.sync();
    let g = rpc.must("gettransaction", json!([withdrawal]));
    c.check(
        "withdrawal: it is confirmed again, under the same id, in a block of the new chain",
        g.result()["confirmations"].as_i64().is_some_and(|n| n >= 1)
            && g.result()["blockhash"]
                .as_str()
                .is_some_and(|h| h != old_block),
        g.brief(),
    );
    c.check(
        "withdrawal: the customer was paid exactly once",
        customer.received_at(&paid_to) == 50_000_000,
        customer.received_at(&paid_to),
    );
    let poll = rpc.must("listsinceblock", json!([cursor]));
    let now: Vec<Value> = poll.result()["transactions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    c.check(
        "deposit: the deposit is in the new chain and is listed again, once",
        now.iter()
            .filter(|t| {
                t["txid"] == deposit.as_str()
                    && t["category"] == "receive"
                    && t["confirmations"].as_i64().is_some_and(|n| n >= 1)
            })
            .count()
            == 1,
        now.len(),
    );
    let g = rpc.must("gettransaction", json!([reward_txid]));
    let gone = a
        .client()
        .utxo(&OutPoint {
            txid: id(&reward_txid),
            index: reward_vout,
        })
        .expect("utxo")
        .is_none();
    c.check(
        "reward: blocks later it is still an orphan, and its outpoint does not exist on the new chain",
        g.result()["details"][0]["category"] == "orphan" && gone,
        g.brief(),
    );
    c.check(
        "balance: at the end it is the deposits less the withdrawal and its fee",
        rpc.balance() == 2 * COIN + 70_000_000 - 50_000_000 - fee,
        rpc.balance(),
    );

    let exit = daemon.stop();
    miner_a.stop();
    a.stop();
    b.stop();
    std::thread::sleep(Duration::from_millis(300));
    c.check(
        "end: the daemon stopped in order and no port is left open",
        exit == Some(0)
            && ![p(A_P2P), p(A_API), p(B_P2P), p(B_API), p(RPC)]
                .into_iter()
                .any(port_is_open),
        format!("{exit:?}"),
    );
    c
}

fn story() -> &'static Checks {
    static STORY: OnceLock<Checks> = OnceLock::new();
    STORY.get_or_init(run)
}

#[test]
fn a_reorganisation_of_four_or_more_blocks_is_followed() {
    story().assert_group("before:");
    story().assert_group("reorg:");
    story().assert_group("end:");
}

#[test]
fn removed_lists_the_withdrawal_the_deposit_and_the_orphaned_reward() {
    story().assert_group("removed:");
}

#[test]
fn a_withdrawal_of_an_abandoned_branch_is_kept_and_confirmed_once() {
    story().assert_group("withdrawal:");
    story().assert_group("balance:");
}

#[test]
fn a_deposit_of_an_abandoned_branch_is_listed_again_when_it_is_mined_again() {
    story().assert_group("deposit:");
}

#[test]
fn an_immature_reward_of_an_abandoned_branch_is_gone_for_good() {
    story().assert_group("reward:");
}
