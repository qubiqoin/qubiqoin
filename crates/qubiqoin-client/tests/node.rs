//! `qubiqoin-client` against real `qubiqoind` processes and the real miner
//! on a loopback devnet.
//!
//! One story is run once (two nodes, a miner, wallets, a tampering proxy);
//! every process is stopped at its end, and the tests below assert on what
//! it recorded. Logical ports 42600 to 42612, each a free port of its own
//! (`devnet::port`). Needs the release binaries:
//! `cargo build --release -p qubiqoind -p qubiqoin-miner`.
//!
//! The wallets use fixed TEST entropy. Nothing here prints a phrase.

#[path = "devnet/mod.rs"]
mod devnet;

use devnet::{Miner, Node, Tamper, TamperProxy, port_is_open, wait_agree, work_dir};
use qubiqoin_client::http::NodeClient;
use qubiqoin_client::{
    ClientError, HttpSource, Mode, NameStatus, NodeOutcome, NodeSource, PrivacyReducing,
    SyncStatus, TxStatus, Verification,
};
use qubiqoin_core::Network;
use qubiqoin_core::emission::COIN;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::types::Block;
use qubiqoin_light::{LightClient, NameLevel, ResolveMode, SourceOutcome, SyncOptions};
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::state::HistoryKind;
use qubiqoin_wallet_core::wallet::{Balance, SignOptions, Wallet, WalletOptions};
use qubiqoin_wallet_core::{ChainSource, WalletError};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const NET: Network = Network::Devnet;
const A_P2P: u16 = 42600;
const A_API: u16 = 42601;
const B_P2P: u16 = 42602;
const B_API: u16 = 42603;
const PROXY: u16 = 42610;

/// TEST wallet number `i`: fixed public entropy, never to be used for money.
fn test_wallet(i: u8) -> Wallet {
    let phrase = RecoveryPhrase::from_entropy(&[i; 48]);
    Wallet::create(
        NET,
        &phrase,
        "",
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit: 3,
        },
    )
    .expect("test wallet")
}

/// What one tampering case showed.
#[derive(Debug)]
struct TamperCase {
    kind: Tamper,
    /// Answers the proxy altered, with the tampering node alone.
    altered_alone: usize,
    /// The node alone: the wallet's synchronisation result.
    alone_sync_error: Option<String>,
    alone_status: SyncStatus,
    alone_balance: Balance,
    /// The tampering node next to an honest one.
    altered_pair: usize,
    pair_sync_ok: bool,
    pair_status: SyncStatus,
    pair_balance: Balance,
    pair_outputs: usize,
}

#[derive(Debug)]
struct Routes {
    info_ok: bool,
    fee_min_relay: u64,
    header_matches_hash: bool,
    filters_len: usize,
    payout_block_payouts: usize,
    raw_block_decodes: bool,
    payout_utxo_reward: bool,
    miner_address_matches: bool,
    name_state: NameStatus,
    unknown_tx_is_none: bool,
    mempool_count: u64,
    archive_summary_balance: u64,
    archive_utxos: usize,
    archive_txs: usize,
    full_node_address_error: ClientError,
    full_node_history_error: ClientError,
    refused_cursor: bool,
}

#[derive(Debug)]
struct LightRun {
    outcome: SourceOutcome,
    tip_height: u64,
    block_ok: bool,
    payouts: usize,
    filters: usize,
    name_level: NameLevel,
}

#[derive(Debug)]
struct Story {
    node_height: u64,
    remote_status: SyncStatus,
    remote_height: Option<u64>,
    headers_equal: bool,
    balance_remote: Balance,
    mined_entries: usize,
    blocks_fetched: usize,
    balance_local: Balance,
    local_mode: Mode,
    routes: Routes,
    light: LightRun,
    // The payment.
    sign_seconds: f64,
    tx_inputs: usize,
    mempool_status: Option<TxStatus>,
    confirmed_status: Option<TxStatus>,
    receiver_balance: Balance,
    payment_value: u64,
    new_utxo_remote: (bool, Verification),
    new_utxo_local: (bool, Verification),
    spent_utxo_is_none: bool,
    honest_balance: Balance,
    honest_outputs: usize,
    cases: Vec<TamperCase>,
    final_height: u64,
    exit_codes: Vec<(String, Option<i32>)>,
    ports_closed: bool,
}

fn routes(a: &NodeClient, b: &NodeClient, mining_address: &str, payout_height: u64) -> Routes {
    let info = a.info().expect("info");
    let fee = a.fee().expect("fee");
    let by_height = a.header_at(payout_height).expect("header").expect("header");
    let by_hash = a
        .header_by_hash(&by_height.hash)
        .expect("header by hash")
        .expect("header by hash");
    let filters = a.filters(0, 5).expect("filters");
    let one = a.filter(payout_height).expect("filter").expect("filter");
    let summary = a.block_at(payout_height).expect("block").expect("block");
    let raw = a.raw_block(payout_height).expect("raw").expect("raw");
    let raw_by_hash = a
        .raw_block_by_hash(&summary.hash)
        .expect("raw by hash")
        .expect("raw by hash");
    let decoded = Block::from_bytes(&raw).is_ok_and(|blk| blk.header == summary.header);
    let payout = summary.payouts.first().expect("a payout").clone();
    let utxo = a.utxo(&payout.outpoint).expect("utxo");
    let miner = a.miner(mining_address).expect("miner");
    let name = a.name(b"alice").expect("name");
    let unknown = [0x5a; 32];
    let summary_a = a
        .address_summary(PrivacyReducing, mining_address)
        .expect("address summary");
    let utxos = a
        .address_utxos(PrivacyReducing, mining_address, None)
        .expect("address utxos");
    let txs = a
        .address_txs(PrivacyReducing, mining_address, None)
        .expect("address txs");
    Routes {
        info_ok: info.network == NET
            && info.genesis == NET.params().genesis_hash()
            && info.is_archive()
            && info.height >= payout_height,
        fee_min_relay: fee.min_relay,
        header_matches_hash: by_hash == by_height
            && by_height.header.hash() == by_height.hash
            && one.block_hash == by_height.hash
            && raw == raw_by_hash,
        filters_len: filters.len(),
        payout_block_payouts: summary.payouts.len(),
        raw_block_decodes: decoded,
        payout_utxo_reward: utxo.is_some_and(|u| {
            u.reward && u.output.value == payout.value && u.height == payout_height
        }),
        miner_address_matches: miner.address == mining_address,
        name_state: name.state,
        unknown_tx_is_none: a.tx(&unknown).expect("tx").is_none()
            && a.raw_tx(&unknown).expect("raw tx").is_none()
            && a.utxo(&OutPoint {
                txid: unknown,
                index: 0,
            })
            .expect("utxo")
            .is_none(),
        mempool_count: a.mempool().expect("mempool").count,
        archive_summary_balance: summary_a.confirmed + summary_a.immature,
        archive_utxos: utxos.items.len(),
        archive_txs: txs.items.len(),
        full_node_address_error: b
            .address_summary(PrivacyReducing, mining_address)
            .expect_err("a full node has no address index"),
        full_node_history_error: b
            .name_history(b"alice")
            .expect_err("a full node has no name history"),
        refused_cursor: a
            .address_txs(PrivacyReducing, mining_address, Some("../x"))
            .is_err(),
    }
}

/// `qubiqoin-light`'s own client over [`HttpSource`], with the sampled
/// proof of the tip on.
fn light_run(url: &str, payout_height: u64) -> LightRun {
    let mut light = LightClient::new(NET.params()).expect("light client");
    light.add_source(Box::new(HttpSource::new(
        NodeClient::new(url).expect("url"),
        NET,
    )));
    let report = light.sync_with(SyncOptions::at(qubiqoin_core::now()));
    let outcome = report.sources[0].1.clone();
    let block_ok = light
        .block(payout_height)
        .is_ok_and(|b| b.header.height == payout_height);
    let payouts = light.payouts(payout_height).map_or(0, |p| p.len());
    let filters = light.filters(0, 5).map_or(0, |f| f.len());
    let name = light
        .resolve_name(b"alice", ResolveMode::Current)
        .expect("name resolution");
    LightRun {
        outcome,
        tip_height: report.tip_height,
        block_ok,
        payouts,
        filters,
        name_level: name.level,
    }
}

fn tamper_case(kind: Tamper, node_api: u16, honest_url: &str) -> TamperCase {
    // The tampering node alone.
    let proxy = TamperProxy::start(devnet::port(A_P2P, PROXY), node_api, kind);
    let alone = NodeSource::remote(NET, &[proxy.url()]).expect("source");
    alone.refresh().expect("refresh");
    let mut wallet = test_wallet(1);
    let alone_sync_error = wallet.sync(&alone).err().map(|e| e.to_string());
    let alone_status = alone.status().expect("status");
    let alone_balance = wallet.balance();
    let altered_alone = proxy.tampered();
    drop(alone);

    // The tampering node first, an honest node second.
    let pair = NodeSource::remote(NET, &[proxy.url(), honest_url.to_string()]).expect("source");
    pair.refresh().expect("refresh");
    let mut wallet = test_wallet(1);
    let pair_sync = wallet.sync(&pair);
    let pair_status = pair.status().expect("status");
    TamperCase {
        kind,
        altered_alone,
        alone_sync_error,
        alone_status,
        alone_balance,
        altered_pair: proxy.tampered() - altered_alone,
        pair_sync_ok: pair_sync.is_ok(),
        pair_status,
        pair_balance: wallet.balance(),
        pair_outputs: wallet.state().outputs.len(),
    }
}

fn run() -> Story {
    // The real ports (`devnet::port`).
    let [a_p2p, a_api, b_p2p, b_api, proxy_port] =
        [A_P2P, A_API, B_P2P, B_API, PROXY].map(|p| devnet::port(A_P2P, p));
    let work = work_dir("client-node");
    let mut a = Node::start_mode(&work, "node-a", a_p2p, a_api, &[], "archive");
    let mut b = Node::start(&work, "node-b", b_p2p, b_api, &[a_p2p]);

    let mut wallet = test_wallet(1);
    let mining_address = wallet.mining_address().expect("mining address").encode();
    let second_address = wallet
        .rotate_mining_address()
        .expect("mining address")
        .encode();
    let mut miner = Miner::start_pair(
        &work,
        "miner",
        &a.url(),
        &mining_address,
        &second_address,
        2,
    );
    // Payouts every 4 blocks, mature after 2. How much a payout holds
    // depends on the shares found: mine until the wallet can spend 1 QBQ.
    miner.mine_to(&a, 12);
    {
        let probe = NodeSource::local(NET, &a.url()).expect("local source");
        let mut copy = test_wallet(1);
        loop {
            probe.sync_wallet(&mut copy).expect("sync");
            if copy.balance().available >= COIN {
                break;
            }
            assert!(a.height() < 60, "the wallet did not earn 1 QBQ");
            miner.mine(&a, 1);
        }
    }
    assert!(
        wait_agree(&[&a, &b], Duration::from_secs(60)),
        "nodes agree"
    );
    let node_height = a.height();

    // An untrusted pair of nodes.
    let urls = [a.url(), b.url()];
    let remote = NodeSource::remote(NET, &urls).expect("remote source");
    let remote_status = remote.refresh().expect("refresh");
    let report = wallet.sync(&remote).expect("wallet sync");
    let served = a.client().headers(0, 2000).expect("headers");
    let headers_equal = served.len() as u64 == node_height + 1
        && served
            .iter()
            .all(|h| remote.verified_header(h.height).expect("header").as_ref() == Some(h));
    let balance_remote = wallet.balance();
    let mined_entries = wallet
        .state()
        .history
        .iter()
        .filter(|e| e.kind == HistoryKind::Mined)
        .count();
    let payout_height = wallet
        .state()
        .outputs
        .values()
        .map(|o| o.height)
        .min()
        .expect("a reward output");

    // The same wallet through its own node on this computer.
    let local = NodeSource::local(NET, &a.url()).expect("local source");
    let mut same = test_wallet(1);
    local.sync_wallet(&mut same).expect("local sync");
    let balance_local = same.balance();

    let routes = routes(&a.client(), &b.client(), &mining_address, payout_height);
    let light = light_run(&a.url(), payout_height);

    // A payment through the verified source: plan, sign, dry run, broadcast.
    let mut receiver = test_wallet(2);
    let to = receiver.new_address(None).expect("address");
    let payment_value = COIN / 2;
    let rate = remote.fee_estimate().expect("fee").min_relay;
    let mut plan = wallet
        .plan_payment(&[(to.commitment, payment_value)], rate)
        .expect("plan");
    let tx_inputs = plan.psqt.tx.inputs.len();
    let spent_input = plan.psqt.tx.inputs[0];
    let started = Instant::now();
    wallet
        .sign_psqt(&mut plan.psqt, &SignOptions::default())
        .expect("sign");
    let sign_seconds = started.elapsed().as_secs_f64();
    let verified = wallet
        .finalize_psqt(&mut plan.psqt, &remote, Some(plan.fee_ceiling))
        .expect("dry run");
    let txid = wallet.broadcast(verified, &remote).expect("broadcast");
    let mempool_status = remote.tx_info(&txid).expect("tx info").map(|t| t.status);
    // The miner may finish the block it was working on, which does not hold
    // the transaction yet; the one after it does.
    for _ in 0..5 {
        miner.mine(&a, 1);
        if a.client()
            .tx(&txid)
            .expect("tx")
            .is_some_and(|t| t.status == TxStatus::Confirmed)
        {
            break;
        }
    }
    assert!(
        wait_agree(&[&a, &b], Duration::from_secs(60)),
        "nodes agree"
    );
    remote.sync_wallet(&mut wallet).expect("sync");
    remote.sync_wallet(&mut receiver).expect("sync");
    local.refresh().expect("refresh");
    let confirmed_status = remote.tx_info(&txid).expect("tx info").map(|t| t.status);
    let new_output = OutPoint { txid, index: 0 };
    let r = remote.utxo_verified(&new_output).expect("utxo");
    let l = local.utxo_verified(&new_output).expect("utxo");
    let spent = remote.utxo_verified(&spent_input).expect("utxo");

    // What an honest synchronisation of a fresh wallet gives now.
    let mut honest = test_wallet(1);
    remote.sync_wallet(&mut honest).expect("sync");
    let honest_balance = honest.balance();
    let honest_outputs = honest.state().outputs.len();
    drop(remote);
    drop(local);

    let cases = [
        Tamper::Header,
        Tamper::Filter,
        Tamper::Block,
        Tamper::Payouts,
    ]
    .into_iter()
    .map(|kind| tamper_case(kind, a_api, &b.url()))
    .collect();

    let final_height = a.height();
    let exit_codes = vec![
        ("miner".to_string(), miner.stop()),
        ("node-b".to_string(), b.stop()),
        ("node-a".to_string(), a.stop()),
    ];
    std::thread::sleep(Duration::from_millis(300));
    let ports_closed = ![a_p2p, a_api, b_p2p, b_api, proxy_port]
        .into_iter()
        .any(port_is_open);

    Story {
        node_height,
        remote_height: wallet.height(),
        remote_status,
        headers_equal,
        balance_remote,
        mined_entries,
        blocks_fetched: report.blocks_fetched,
        balance_local,
        local_mode: Mode::LocalFullNode,
        routes,
        light,
        sign_seconds,
        tx_inputs,
        mempool_status,
        confirmed_status,
        receiver_balance: receiver.balance(),
        payment_value,
        new_utxo_remote: (r.value.is_some(), r.level),
        new_utxo_local: (l.value.is_some(), l.level),
        spent_utxo_is_none: spent.value.is_none(),
        honest_balance,
        honest_outputs,
        cases,
        final_height,
        exit_codes,
        ports_closed,
    }
}

fn story() -> &'static Story {
    static STORY: OnceLock<Result<Story, String>> = OnceLock::new();
    let s = STORY.get_or_init(|| {
        std::panic::catch_unwind(run).map_err(|e| {
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "the story panicked".into())
        })
    });
    match s {
        Ok(s) => s,
        Err(e) => panic!("the devnet story failed: {e}"),
    }
}

fn case(kind: Tamper) -> &'static TamperCase {
    story()
        .cases
        .iter()
        .find(|c| c.kind == kind)
        .expect("tamper case")
}

#[test]
fn two_nodes_agree_and_every_header_is_verified() {
    let s = story();
    assert!(s.node_height >= 12);
    assert_eq!(s.remote_status.tip.height, s.node_height);
    assert_eq!(s.remote_status.agreeing, 2, "{:?}", s.remote_status);
    assert_eq!(s.remote_status.usable, 2);
    assert!(s.remote_status.changed);
    assert!(s.remote_status.verified_work > 0);
    assert!(
        s.remote_status
            .nodes
            .iter()
            .any(|n| matches!(n.last, NodeOutcome::Adopted { .. })),
        "{:?}",
        s.remote_status
    );
    assert!(s.headers_equal, "verified headers are the node's headers");
}

#[test]
fn a_wallet_syncs_from_genesis_through_mined_blocks() {
    let s = story();
    assert!(s.remote_height.is_some_and(|h| h >= s.node_height));
    assert!(s.mined_entries >= 1, "reward payouts in the history");
    assert!(s.blocks_fetched >= 1, "blocks with payouts were fetched");
    let total = s.balance_remote.available + s.balance_remote.immature;
    assert!(total > 0, "{:?}", s.balance_remote);
    assert!(s.balance_remote.available > 0, "matured rewards");
}

#[test]
fn the_local_mode_gives_the_same_wallet() {
    let s = story();
    assert_eq!(s.local_mode, Mode::LocalFullNode);
    assert_eq!(s.balance_local, s.balance_remote);
}

#[test]
fn typed_routes_answer_as_documented() {
    let r = &story().routes;
    assert!(r.info_ok);
    assert!(r.fee_min_relay >= 1);
    assert!(r.header_matches_hash);
    assert_eq!(r.filters_len, 5);
    assert!(r.payout_block_payouts >= 1);
    assert!(r.raw_block_decodes);
    assert!(r.payout_utxo_reward);
    assert!(r.miner_address_matches);
    assert_eq!(r.name_state, NameStatus::Available);
    assert!(r.unknown_tx_is_none);
    assert_eq!(r.mempool_count, 0);
    assert!(r.archive_summary_balance > 0);
    assert!(r.archive_utxos >= 1);
    assert!(r.archive_txs >= 1);
    assert_eq!(r.full_node_address_error, ClientError::NotAvailable);
    assert_eq!(r.full_node_history_error, ClientError::NotAvailable);
    assert!(r.refused_cursor);
}

#[test]
fn the_light_client_runs_over_the_http_source() {
    let l = &story().light;
    assert!(
        matches!(l.outcome, SourceOutcome::Adopted { .. }),
        "{:?}",
        l.outcome
    );
    assert!(l.tip_height >= 12);
    assert!(l.block_ok);
    assert!(l.payouts >= 1);
    assert_eq!(l.filters, 5);
    // No node serves a record for a name nobody registered.
    assert_eq!(l.name_level, NameLevel::AbsenceClaimed);
}

#[test]
fn a_payment_is_signed_checked_broadcast_and_seen() {
    let s = story();
    assert!(s.tx_inputs >= 1);
    assert!(s.sign_seconds > 0.0);
    assert_eq!(s.mempool_status, Some(TxStatus::Mempool));
    assert_eq!(s.confirmed_status, Some(TxStatus::Confirmed));
    assert_eq!(s.receiver_balance.available, s.payment_value);
    assert_eq!(s.new_utxo_remote, (true, Verification::InclusionProven));
    assert_eq!(s.new_utxo_local, (true, Verification::OwnNode));
    assert!(s.spent_utxo_is_none);
    println!(
        "signing {} input(s) took {:.2} s",
        s.tx_inputs, s.sign_seconds
    );
}

/// With the tampering node alone, nothing it altered is believed and the
/// node is dropped; next to an honest node the wallet gets the honest
/// result and only the tampering node is dropped.
fn assert_rejected(kind: Tamper) {
    let s = story();
    let c = case(kind);
    assert!(c.altered_alone >= 1, "the proxy altered an answer: {c:?}");
    assert_eq!(c.alone_status.usable, 0, "{c:?}");
    let node = &c.alone_status.nodes[0];
    assert!(node.dropped.is_some(), "the node is dropped: {c:?}");
    assert_eq!(
        c.alone_balance.total(),
        0,
        "nothing from the tampering node was believed: {c:?}"
    );
    assert!(c.altered_pair >= 1, "{c:?}");
    assert!(c.pair_sync_ok, "{c:?}");
    assert_eq!(c.pair_status.usable, 1, "{c:?}");
    assert!(c.pair_status.nodes[0].dropped.is_some(), "{c:?}");
    assert!(c.pair_status.nodes[1].dropped.is_none(), "{c:?}");
    assert_eq!(c.pair_status.tip.height, s.final_height, "{c:?}");
    assert_eq!(c.pair_balance, s.honest_balance, "{c:?}");
    assert_eq!(c.pair_outputs, s.honest_outputs, "{c:?}");
    println!(
        "{kind:?}: dropped because: {}",
        node.dropped.as_deref().unwrap_or("")
    );
}

#[test]
fn a_tampered_header_is_rejected_and_the_node_dropped() {
    assert_rejected(Tamper::Header);
    let c = case(Tamper::Header);
    // No header of the tampering node was adopted.
    assert_eq!(c.alone_status.tip.height, 0);
}

#[test]
fn a_tampered_filter_is_rejected_and_the_node_dropped() {
    assert_rejected(Tamper::Filter);
    let c = case(Tamper::Filter);
    assert!(c.alone_sync_error.is_some(), "{c:?}");
    assert!(
        c.alone_status.nodes[0]
            .dropped
            .as_deref()
            .is_some_and(|r| r.contains("filter")),
        "{c:?}"
    );
}

#[test]
fn a_tampered_block_is_rejected_and_the_node_dropped() {
    assert_rejected(Tamper::Block);
    let c = case(Tamper::Block);
    assert!(c.alone_sync_error.is_some(), "{c:?}");
    assert!(
        c.alone_status.nodes[0]
            .dropped
            .as_deref()
            .is_some_and(|r| r.contains("block")),
        "{c:?}"
    );
}

#[test]
fn a_tampered_payout_list_is_rejected_and_the_node_dropped() {
    assert_rejected(Tamper::Payouts);
    let c = case(Tamper::Payouts);
    assert!(c.alone_sync_error.is_some(), "{c:?}");
    assert!(
        c.alone_status.nodes[0]
            .dropped
            .as_deref()
            .is_some_and(|r| r.contains("payout")),
        "{c:?}"
    );
}

#[test]
fn every_process_stops_cleanly() {
    let s = story();
    for (name, code) in &s.exit_codes {
        assert_eq!(*code, Some(0), "{name} stopped with the line `stop`");
    }
    assert!(s.ports_closed, "nothing listens on the test ports any more");
}

#[test]
fn a_wallet_error_names_the_rejection() {
    // The wallet reports rejected chain data as such, without a panic.
    let c = case(Tamper::Filter);
    let text = c.alone_sync_error.clone().unwrap_or_default();
    assert!(
        text.contains("chain source") || text.contains("chain data"),
        "{text}"
    );
    let _: fn(WalletError) = |_| {};
}
