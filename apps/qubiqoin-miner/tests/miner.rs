//! End-to-end tests of the `qubiqoin-miner` binary against a mock node
//! (`common`), on DEVNET parameters.
//!
//! The mock node builds real devnet templates and validates every
//! submission with the consensus code, but it is not `qubiqoind`: a run
//! against the real daemon is still to be done.
//!
//! GPU tests use DEVNET parameters only and run for a few seconds. A test
//! that finds no usable device prints a line starting with `SKIPPED` and
//! returns; one that ran prints a line starting with `RAN`. Run with
//! `--nocapture` to see which.

mod common;

use common::{Miner, MockNode, Mode, PAYOUT, free_port, payout_address, run_miner, usable_devices};
use qubiqoin_core::Network;
use serde_json::Value;
use std::time::Duration;

const LONG: Duration = Duration::from_secs(60);

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn devnet_args<'a>(node: &'a MockNode, address: &'a str, more: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec!["--node", node.url.as_str(), "--address", address];
    v.extend_from_slice(more);
    v
}

#[test]
fn help_names_every_flag_and_says_no_key_is_ever_needed() {
    for flag in ["--help", "-h"] {
        let out = run_miner(&[flag]);
        assert!(out.status.success());
        let help = text(&out.stdout);
        for wanted in [
            "--node",
            "QUBIQOIN_NODE",
            "http://127.0.0.1:40334",
            "--address",
            "QUBIQOIN_MINER_ADDRESS",
            "--address-file",
            "--backend",
            "--threads",
            "--max-cpu",
            "--devices",
            "--batch",
            "--json",
            "--list-devices",
            "--stdin-control",
            "never needs, reads or accepts a private key or a recovery phrase",
        ] {
            assert!(help.contains(wanted), "{flag}: no {wanted:?} in\n{help}");
        }
        // The other process on this machine listens on 30333/30334: the
        // miner must not default to either.
        assert!(!help.contains("3033"), "{help}");
    }
    let out = run_miner(&["--help"]);
    let help = text(&out.stdout);
    for value in ["auto", "cpu", "cuda", "opencl"] {
        assert!(help.contains(value), "{value}");
    }
    let version = run_miner(&["--version"]);
    assert!(text(&version.stdout).starts_with("qubiqoin-miner "));
}

#[test]
fn list_devices_prints_the_cpu_and_every_gpu() {
    let out = run_miner(&["--list-devices"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let listing = text(&out.stdout);
    println!("--list-devices on this machine:\n{listing}");
    let mut lines = listing.lines();
    let first = lines.next().unwrap();
    let cores: usize = first
        .strip_prefix("CPU: ")
        .and_then(|r| r.strip_suffix(" logical cores"))
        .unwrap_or_else(|| panic!("first line: {first:?}"))
        .parse()
        .unwrap();
    assert!(cores >= 1);
    for line in lines {
        assert!(
            line.starts_with("CUDA ") || line.starts_with("OpenCL ") || line.contains(':'),
            "{line:?}"
        );
    }

    let out = run_miner(&["--list-devices", "--json"]);
    assert!(out.status.success());
    let stdout = text(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "one JSON object on one line");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["cpu_threads"], cores);
    let gpus = v["gpus"].as_array().unwrap();
    for g in gpus {
        assert!(g["backend"] == "cuda" || g["backend"] == "opencl", "{g}");
        assert!(g["index"].is_u64() && g["name"].is_string() && g["memory_mib"].is_u64());
        assert_eq!(g["usable"] == true, g["error"].is_null(), "{g}");
    }
    assert!(v["notes"].is_array());
    // The listing needs no address and no node.
    assert!(text(&out.stderr).is_empty(), "{}", text(&out.stderr));
}

#[test]
fn a_command_line_that_cannot_be_used_ends_with_status_2() {
    let devnet = payout_address(Network::Devnet);
    let mainnet = qubiqoin_core::address::Address::new(Network::Mainnet, PAYOUT).encode();
    let phrase = "abandon-00 ability-01 able-02 about-03";
    let cases: [(&[&str], &str); 7] = [
        (&[], "--address"),
        (&["--address", "alice.q"], "Q-ID name is not accepted"),
        (&["--address", mainnet.as_str()], "has not launched"),
        (&["--address", phrase], "never give it a recovery phrase"),
        (&["--address", "dqbq1notanaddress"], "not valid"),
        (
            &["--address", devnet.as_str(), "--node", "127.0.0.1:1"],
            "http://",
        ),
        (
            &["--address", devnet.as_str(), "--private-key", "x"],
            "unexpected argument",
        ),
    ];
    for (args, wanted) in cases {
        let out = run_miner(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains(wanted), "{args:?}: {stderr}");
        assert!(text(&out.stdout).is_empty(), "{args:?}");
    }
    // What was given where the address belongs is never repeated.
    let out = run_miner(&["--address", phrase]);
    assert!(!text(&out.stderr).contains("abandon"));
    // With --json the same failure is an event, on standard output.
    let out = run_miner(&["--json", "--address", "alice.q"]);
    assert_eq!(out.status.code(), Some(2));
    let events: Vec<Value> = text(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(events[0]["event"], "error");
    assert_eq!(events[0]["fatal"], true);
    assert_eq!(events[0]["code"], "bad_address");
    assert_eq!(events[1]["state"], "error");
}

/// The whole work protocol on the CPU: templates, shares, a block, states,
/// hashrate reports and a clean stop.
#[test]
fn a_devnet_round_on_the_cpu_finds_shares_and_a_block() {
    let node = MockNode::start(Network::Devnet, Mode::Honest);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &[
            "--backend",
            "cpu",
            "--threads",
            "2",
            "--report-interval",
            "1",
        ],
    ));
    let started = m.wait_for("started", LONG, |v| v["event"] == "started");
    assert_eq!(started["node"], node.url);
    assert_eq!(started["address"], address);
    assert_eq!(started["network"], "devnet");
    assert_eq!(started["backend"], "cpu");
    let device = m.wait_for("device", LONG, |v| v["event"] == "device");
    assert_eq!(device["backend"], "cpu");
    assert_eq!(device["threads"], 2);

    // Shares and blocks, in whatever order they come. (At the devnet's
    // difficulty a round ends within the first few nonces, so hashrate
    // reports are rare here; they are tested where the search lasts.)
    let (mut shares, mut blocks) = (0, 0);
    while shares < 3 || blocks < 2 {
        let v = m.wait_for("shares and blocks", LONG, |v| {
            matches!(v["event"].as_str(), Some("share" | "block"))
        });
        match v["event"].as_str() {
            Some("share") => {
                assert_eq!(v["result"], "accepted", "{v}");
                assert_eq!(v["hash"].as_str().unwrap().len(), 64);
                shares += 1;
            }
            _ => {
                assert_eq!(v["hash"].as_str().unwrap().len(), 64);
                assert!(v["height"].as_u64().unwrap() >= 1);
                blocks += 1;
            }
        }
    }
    let took = m.stop(Duration::from_secs(5));
    println!("RAN: CPU devnet round; stop took {took:?}");
    // One real event of each kind, as the miner wrote it (for the guide).
    for kind in [
        "started", "device", "dataset", "share", "block", "hashrate", "stopped",
    ] {
        if let Some(v) = m.events_named(kind).first() {
            println!("EVENT: {v}");
        }
    }
    for state in ["checking_node", "preparing_dataset", "mining", "stopped"] {
        if let Some(v) = m.seen.iter().find(|v| v["state"] == state) {
            println!("EVENT: {v}");
        }
    }

    // The states came in order, each distinct, and no hashrate was reported
    // before the search began.
    for v in m.events_named("hashrate") {
        assert!(v["hashrate_hs"].as_f64().unwrap() > 0.0, "{v}");
        assert!(v["interval_mining_secs"].as_f64().unwrap() > 0.0, "{v}");
    }
    let order: Vec<&str> = m
        .seen
        .iter()
        .filter(|v| v["event"] == "state" || v["event"] == "hashrate")
        .map(|v| v["state"].as_str().unwrap_or("hashrate"))
        .collect();
    assert_eq!(order[0], "checking_node");
    let first_mining = order.iter().position(|s| *s == "mining").unwrap();
    let preparing = order
        .iter()
        .position(|s| *s == "preparing_dataset")
        .unwrap();
    assert!(preparing < first_mining);
    assert!(
        !order[..first_mining].contains(&"hashrate"),
        "a hashrate before mining: {order:?}"
    );
    assert_eq!(*order.last().unwrap(), "stopped");
    let dataset = m.events_named("dataset")[0].clone();
    assert_eq!(dataset["epoch"], 0);
    assert_eq!(dataset["backend"], "cpu");
    assert_eq!(dataset["dataset_bytes"], 8 << 20);
    let mining = m
        .seen
        .iter()
        .find(|v| v["state"] == "mining")
        .unwrap()
        .clone();
    assert_eq!(mining["height"], 1);
    assert_eq!(mining["difficulty"], "200");
    assert_eq!(mining["share_difficulty"], "6");
    let stopped = m.events_named("stopped")[0].clone();
    assert_eq!(stopped["reason"], "stop");
    assert_eq!(stopped["clean"], true);
    assert!(stopped["accepted_shares"].as_u64().unwrap() >= 5);
    assert!(stopped["blocks"].as_u64().unwrap() >= 2);
    assert_eq!(stopped["rejected_shares"], 0);
    assert!(m.events_named("NOT_JSON").is_empty(), "stdout is JSON only");
    assert!(
        m.events_named("error").is_empty(),
        "{:?}",
        m.events_named("error")
    );

    // What the node saw: every block passed full consensus validation and
    // pays the configured address; nothing was rejected.
    let c = node.counters();
    assert!(c.blocks >= 1 && c.shares >= 1, "{c:?}");
    assert_eq!(c.rejected, 0, "{c:?}");
    assert!(c.addresses.iter().all(|a| *a == address));
    let state = node.state.lock().unwrap();
    assert_eq!(state.chain.height(), c.blocks);
    for h in &state.chain.headers[1..] {
        assert_eq!(h.miner, PAYOUT);
    }
    // The miner's count of blocks is the node's.
    assert_eq!(stopped["blocks"].as_u64().unwrap(), c.blocks);
}

#[test]
fn string_job_ids_are_echoed_back_unchanged() {
    let node = MockNode::start(Network::Devnet, Mode::StringJobIds);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    let mining = m.wait_state("mining", LONG);
    assert!(
        mining["job_id"].as_str().unwrap().starts_with("job-"),
        "{mining}"
    );
    m.wait_for("an accepted submission", LONG, |v| {
        v["event"] == "block" || (v["event"] == "share" && v["result"] == "accepted")
    });
    m.stop(Duration::from_secs(5));
    assert_eq!(node.counters().rejected, 0);
}

/// A dishonest node cannot make the miner work for someone else.
#[test]
fn work_that_pays_another_address_is_refused_and_never_mined() {
    let thief = [0x54; 32];
    let node = MockNode::start(Network::Devnet, Mode::PayOther(thief));
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    let e = m.wait_for("the refusal", LONG, |v| v["event"] == "error");
    assert_eq!(e["code"], "work_pays_another_address");
    assert_eq!(e["fatal"], false);
    let w = m.wait_state("waiting_for_work", LONG);
    println!("EVENT: {e}\nEVENT: {w}");
    assert_eq!(w["code"], "work_pays_another_address");
    assert_eq!(w["attempt"], 1);
    // It keeps asking, with growing waits, and never hashes or submits.
    let again = m.wait_state("waiting_for_work", LONG);
    assert_eq!(again["attempt"], 2);
    assert!(again["retry_in_ms"].as_u64().unwrap() > w["retry_in_ms"].as_u64().unwrap());
    assert!(m.is_running());
    m.stop(Duration::from_secs(5));
    for forbidden in ["mining", "preparing_dataset"] {
        assert!(
            !m.seen.iter().any(|v| v["state"] == forbidden),
            "the miner reached {forbidden}"
        );
    }
    assert!(m.events_named("hashrate").is_empty());
    assert!(m.events_named("share").is_empty() && m.events_named("block").is_empty());
    let c = node.counters();
    assert!(c.templates >= 2);
    assert_eq!(c.submissions, 0, "nothing was mined for the thief");
    assert_eq!(node.height(), 0);
    let stopped = m.events_named("stopped")[0].clone();
    assert_eq!(stopped["hashes"], 0);

    // The same miner works as soon as the node is honest.
    let honest = MockNode::start(Network::Devnet, Mode::Honest);
    let mut m = Miner::start(&devnet_args(
        &honest,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    m.wait_state("mining", LONG);
    m.stop(Duration::from_secs(5));
}

#[test]
fn a_node_on_another_network_is_refused() {
    // A testnet node asked by a miner with a devnet address answers 400
    // (the address is not for its network); the miner waits and says why.
    let node = MockNode::start(Network::Testnet, Mode::Honest);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    let w = m.wait_state("waiting_for_work", LONG);
    assert_eq!(w["code"], "node_error");
    assert!(
        w["reason"].as_str().unwrap().contains("another network"),
        "{w}"
    );
    m.stop(Duration::from_secs(5));
    assert_eq!(node.counters().submissions, 0);
    assert!(!m.seen.iter().any(|v| v["state"] == "mining"));
}

#[test]
fn a_syncing_node_is_waited_for() {
    let node = MockNode::start(Network::Devnet, Mode::Syncing);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    let w = m.wait_state("waiting_for_work", LONG);
    assert_eq!(w["code"], "node_error");
    assert!(w["reason"].as_str().unwrap().contains("503"), "{w}");
    assert!(w["reason"].as_str().unwrap().contains("syncing"), "{w}");
    // Once the node has work, the miner mines.
    node.set_mode(Mode::Honest);
    m.wait_state("mining", LONG);
    m.stop(Duration::from_secs(5));
}

/// A stale job is reported as stale and the miner carries on.
#[test]
fn stale_jobs_are_reported_and_the_miner_carries_on() {
    let node = MockNode::start(Network::Devnet, Mode::StaleAll);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    for i in 0..3 {
        let v = m.wait_for("a stale share", LONG, |v| v["event"] == "share");
        if i == 0 {
            println!("EVENT: {v}");
        }
        assert_eq!(v["result"], "stale", "{v}");
        assert_eq!(v["reason"], "stale");
        assert!(v["hash"].is_null());
    }
    assert!(m.is_running(), "a stale job must not end the miner");
    // The node starts accepting: the same process delivers.
    node.set_mode(Mode::Honest);
    m.wait_for("an accepted submission", LONG, |v| {
        v["event"] == "block" || (v["event"] == "share" && v["result"] == "accepted")
    });
    m.stop(Duration::from_secs(5));
    let stopped = m.events_named("stopped")[0].clone();
    assert!(stopped["stale_shares"].as_u64().unwrap() >= 3);
    assert_eq!(stopped["rejected_shares"], 0);
    assert!(m.events_named("error").is_empty());
    assert!(node.counters().stale >= 3);
}

/// A node that answers "busy" has decided nothing about a solution: it is
/// sent again, and is not counted as rejected.
#[test]
fn a_solution_is_sent_again_to_a_busy_node() {
    let node = MockNode::start(Network::Devnet, Mode::Honest);
    node.set_busy(2);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "cpu", "--threads", "1"],
    ));
    // The first thing the miner reports about a solution is that it was
    // accepted: the two busy answers before it cost nothing.
    let v = m.wait_for("a submission", LONG, |v| {
        matches!(v["event"].as_str(), Some("share" | "block" | "error"))
    });
    assert!(
        v["event"] == "block" || v["result"] == "accepted",
        "the solution was not delivered: {v}"
    );
    assert!(node.counters().submissions >= 3);

    // A node that stays busy: the solution is given up after a few tries,
    // said plainly, and the miner carries on.
    node.set_busy(u64::MAX);
    let e = m.wait_for("the failure", LONG, |v| v["event"] == "error");
    assert_eq!(e["code"], "submit_failed");
    assert_eq!(e["fatal"], false);
    assert!(e["message"].as_str().unwrap().contains("busy"), "{e}");
    assert!(m.is_running());
    node.set_busy(0);
    m.wait_for("an accepted submission", LONG, |v| {
        v["event"] == "block" || (v["event"] == "share" && v["result"] == "accepted")
    });
    m.stop(Duration::from_secs(8));
    let stopped = m.events_named("stopped")[0].clone();
    assert_eq!(stopped["rejected_shares"], 0, "busy is not a rejection");
    assert_eq!(stopped["stale_shares"], 0);
    assert_eq!(node.counters().rejected, 0);
}

/// `stop` on standard input ends the miner with status 0 within seconds.
#[test]
fn stop_on_stdin_ends_a_cpu_miner_with_status_0() {
    let node = MockNode::start(Network::Devnet, Mode::Hard(1 << 100));
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &[
            "--backend",
            "cpu",
            "--threads",
            "2",
            "--report-interval",
            "1",
        ],
    ));
    // Nothing is reported as a hashrate until the search has begun; then a
    // real one is, for the time spent searching.
    let mining = m.wait_state("mining", LONG);
    assert!(m.events_named("hashrate").is_empty());
    assert_eq!(mining["share_difficulty"], (1u128 << 95).to_string());
    let rate = m.wait_for("a hashrate report", LONG, |v| v["event"] == "hashrate");
    println!("EVENT: {rate}");
    let hs = rate["hashrate_hs"].as_f64().unwrap();
    assert!(hs > 1_000.0, "{rate}");
    let (hashes, secs) = (
        rate["interval_hashes"].as_u64().unwrap() as f64,
        rate["interval_mining_secs"].as_f64().unwrap(),
    );
    assert!(secs > 0.0 && secs < 1.5, "{rate}");
    assert!((hs - hashes / secs).abs() < 1.0, "{rate}");
    assert_eq!(rate["accepted_shares"], 0);
    assert_eq!(rate["network_hashrate_hs"], 1000.0, "what the node reports");
    // Lines that are not commands change nothing.
    m.send("stop please");
    m.send("");
    assert!(
        m.collect(Duration::from_millis(300))
            .iter()
            .all(|v| v["event"] != "stopped")
    );
    assert!(m.is_running());
    let took = m.stop(Duration::from_secs(5));
    println!("RAN: stop on CPU took {took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    let stopped = m.events_named("stopped")[0].clone();
    assert_eq!(stopped["clean"], true);
    assert!(stopped["hashes"].as_u64().unwrap() > 0);
    assert_eq!(m.seen.last().unwrap()["event"], "stopped");
}

/// The end of standard input is not a stop: a miner started by a service
/// has no terminal.
#[test]
fn the_end_of_standard_input_is_not_a_stop() {
    let node = MockNode::start(Network::Devnet, Mode::Hard(1 << 100));
    let address = payout_address(Network::Devnet);
    let out = {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_qubiqoin-miner"));
        c.env_remove("QUBIQOIN_NODE")
            .env_remove("QUBIQOIN_MINER_ADDRESS");
        c.args(devnet_args(
            &node,
            &address,
            &[
                "--backend",
                "cpu",
                "--threads",
                "1",
                "--json",
                "--stdin-control",
            ],
        ))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        c.spawn().unwrap()
    };
    let mut child = out;
    std::thread::sleep(Duration::from_secs(2));
    let running = matches!(child.try_wait(), Ok(None));
    let _ = child.kill();
    let _ = child.wait();
    assert!(running, "the miner ended when its standard input ended");
    assert!(node.counters().templates >= 1);
}

#[test]
fn pause_stops_the_search_and_resume_continues_it() {
    let node = MockNode::start(Network::Devnet, Mode::Honest);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &[
            "--backend",
            "cpu",
            "--threads",
            "1",
            "--report-interval",
            "1",
        ],
    ));
    m.wait_state("mining", LONG);
    m.send("pause");
    m.wait_state("paused", LONG);
    // Let a submission that was under way finish, then nothing may arrive.
    std::thread::sleep(Duration::from_millis(300));
    let before = node.counters();
    let quiet = m.collect(Duration::from_millis(2500));
    let after = node.counters();
    assert_eq!(
        before.submissions, after.submissions,
        "submitted while paused"
    );
    assert_eq!(
        before.templates, after.templates,
        "asked for work while paused"
    );
    assert!(
        !quiet
            .iter()
            .any(|v| matches!(v["event"].as_str(), Some("share" | "block"))),
        "{quiet:?}"
    );
    m.send("resume");
    m.wait_state("mining", LONG);
    m.wait_for("a submission after resume", LONG, |v| {
        matches!(v["event"].as_str(), Some("share" | "block"))
    });
    m.stop(Duration::from_secs(5));
}

/// A node that cannot be reached is retried with growing waits, said
/// plainly each time, and the miner neither crashes nor pretends to mine.
#[test]
fn an_unreachable_node_is_retried_with_backoff() {
    let port = free_port();
    let url = format!("http://127.0.0.1:{port}");
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&[
        "--node",
        &url,
        "--address",
        &address,
        "--backend",
        "cpu",
        "--threads",
        "1",
    ]);
    let first = m.wait_state("checking_node", LONG);
    assert_eq!(
        first["attempt"], 0,
        "announced before the first attempt: {first}"
    );
    let mut waits = Vec::new();
    for attempt in 1..=3 {
        let v = m.wait_state("checking_node", LONG);
        assert_eq!(v["attempt"], attempt, "{v}");
        if attempt == 2 {
            println!("EVENT: {v}");
        }
        assert_eq!(v["code"], "node_unreachable");
        assert!(
            v["reason"].as_str().unwrap().contains("cannot be reached"),
            "{v}"
        );
        waits.push(v["retry_in_ms"].as_u64().unwrap());
    }
    assert_eq!(waits, [1000, 2000, 4000]);
    assert!(m.is_running());
    for forbidden in ["mining", "preparing_dataset", "error"] {
        assert!(
            !m.seen.iter().any(|v| v["state"] == forbidden),
            "{forbidden}"
        );
    }
    assert!(m.events_named("hashrate").is_empty());
    assert!(
        m.events_named("error").is_empty(),
        "retrying is not an error"
    );

    // The node comes up on that port: the miner finds it and mines.
    let node = MockNode::start_on(Network::Devnet, Mode::Honest, port);
    m.wait_state("mining", LONG);
    m.wait_for("an accepted submission", LONG, |v| {
        v["event"] == "block" || (v["event"] == "share" && v["result"] == "accepted")
    });
    // The node goes away again; the miner can still be stopped in order.
    drop(node);
    m.stop(Duration::from_secs(8));
}

/// A stop while the node does not answer still ends the miner with status 0.
#[test]
fn stop_ends_a_miner_that_is_waiting_for_a_node() {
    let url = format!("http://127.0.0.1:{}", free_port());
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&["--node", &url, "--address", &address, "--backend", "cpu"]);
    m.wait_for("a retry", LONG, |v| {
        v["state"] == "checking_node" && v["attempt"] == 2
    });
    let took = m.stop(Duration::from_secs(8));
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(m.events_named("stopped").len(), 1);
}

/// A GPU backend that was asked for explicitly never becomes CPU mining.
/// Device index 9999 exists on no machine, so this needs no GPU.
#[test]
fn an_explicit_gpu_backend_fails_instead_of_mining_on_the_cpu() {
    let node = MockNode::start(Network::Devnet, Mode::Honest);
    let address = payout_address(Network::Devnet);
    for backend in ["cuda", "opencl"] {
        let mut m = Miner::start(&devnet_args(
            &node,
            &address,
            &["--backend", backend, "--devices", "9999"],
        ));
        let (status, _) = m.wait_exit(LONG);
        assert_eq!(status.code(), Some(1), "{backend}");
        let e = m.events_named("error")[0].clone();
        println!("EVENT: {e}");
        assert_eq!(e["fatal"], true);
        assert_eq!(e["code"], "no_usable_device");
        assert!(
            e["message"].as_str().unwrap().starts_with("no usable"),
            "{e}"
        );
        assert!(m.events_named("device").is_empty(), "no device was used");
        assert!(m.seen.iter().any(|v| v["state"] == "error"));
        assert!(!m.seen.iter().any(|v| v["state"] == "mining"));
        assert_eq!(m.events_named("stopped")[0]["reason"], "error");
    }
    assert_eq!(node.counters().templates, 0, "the node was never asked");

    // `auto` is the permission to fall back, and the miner says that it did.
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", "auto", "--devices", "9999", "--threads", "1"],
    ));
    let e = m.wait_for("the fallback notice", LONG, |v| v["event"] == "error");
    println!("EVENT: {e}");
    assert_eq!(e["fatal"], false);
    assert_eq!(e["code"], "gpu_unavailable");
    assert_eq!(e["fallback"], "cpu");
    let d = m.wait_for("device", LONG, |v| v["event"] == "device");
    assert_eq!(d["backend"], "cpu");
    m.wait_state("mining", LONG);
    m.stop(Duration::from_secs(5));
}

/// Without `--json` nothing is written to standard output, and a person can
/// read what happened on standard error.
#[test]
fn without_json_the_report_is_for_people() {
    let node = MockNode::start(Network::Devnet, Mode::Honest);
    let address = payout_address(Network::Devnet);
    let mut child = {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_qubiqoin-miner"));
        c.env_remove("QUBIQOIN_NODE")
            .env_remove("QUBIQOIN_MINER_ADDRESS");
        c.args(devnet_args(
            &node,
            &address,
            &[
                "--backend",
                "cpu",
                "--threads",
                "1",
                "--stdin-control",
                "--report-interval",
                "1",
            ],
        ))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
        c.spawn().unwrap()
    };
    // A block at the devnet's difficulty, then a search that lasts (work no
    // share meets) for long enough to see status lines.
    let began = std::time::Instant::now();
    while node.counters().blocks == 0 && began.elapsed() < LONG {
        std::thread::sleep(Duration::from_millis(50));
    }
    node.set_mode(Mode::Hard(1 << 100));
    std::thread::sleep(Duration::from_millis(3500));
    use std::io::Write as _;
    child.stdin.as_mut().unwrap().write_all(b"stop\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).is_empty(), "{}", text(&out.stdout));
    let log = text(&out.stderr);
    for wanted in [
        "qubiqoin-miner ",
        "CPU x1 threads",
        &node.url,
        &address,
        "preparing epoch 0",
        "epoch 0 ready in",
        "BLOCK FOUND at height",
        "H/s",
        "stopped",
    ] {
        assert!(log.contains(wanted), "no {wanted:?} in\n{log}");
    }
}

/// Runs a GPU backend for a few seconds on DEVNET parameters and stops it.
fn gpu_round(backend: &str) {
    let devices = usable_devices(backend);
    if devices.is_empty() {
        println!("SKIPPED: no usable {backend} device on this machine");
        return;
    }
    let name = devices[0]["name"].as_str().unwrap_or("?").to_string();
    let index = devices[0]["index"].to_string();

    // A real round: shares and blocks, every GPU solution verified on the
    // CPU by the miner and then by the node's consensus code.
    let node = MockNode::start(Network::Devnet, Mode::Honest);
    let address = payout_address(Network::Devnet);
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &["--backend", backend, "--devices", &index],
    ));
    let d = m.wait_for("device", LONG, |v| v["event"] == "device");
    assert_eq!(d["backend"], backend);
    let prep = m.wait_state("preparing_dataset", LONG);
    assert_eq!(prep["backend"], backend);
    m.wait_state("mining", LONG);
    m.wait_for("a block", LONG, |v| v["event"] == "block");
    let took = m.stop(Duration::from_secs(12));
    assert!(took < Duration::from_secs(10), "{took:?}");
    let stopped = m.events_named("stopped")[0].clone();
    assert_eq!(stopped["clean"], true, "the device was released in order");
    assert!(
        m.events_named("error").is_empty(),
        "{:?}",
        m.events_named("error")
    );
    let c = node.counters();
    assert!(c.blocks >= 1, "{c:?}");
    assert_eq!(c.rejected, 0, "{c:?}");
    let round_stop = took;

    // A stop in the middle of a long search: the launch that is running
    // ends, the device is released, the process ends with status 0.
    let node = MockNode::start(Network::Devnet, Mode::Hard(1 << 100));
    let mut m = Miner::start(&devnet_args(
        &node,
        &address,
        &[
            "--backend",
            backend,
            "--devices",
            &index,
            "--report-interval",
            "1",
        ],
    ));
    m.wait_state("mining", LONG);
    let rate = m.wait_for("a hashrate", LONG, |v| v["event"] == "hashrate");
    assert!(rate["hashrate_hs"].as_f64().unwrap() > 0.0);
    let took = m.stop(Duration::from_secs(12));
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert_eq!(m.events_named("stopped")[0]["clean"], true);
    assert_eq!(node.counters().submissions, 0);
    println!(
        "RAN: {backend} on {name} (DEVNET parameters): round with {} block(s), stop took {round_stop:?}; stop during search took {took:?}",
        c.blocks
    );
}

#[test]
fn stop_on_stdin_ends_a_cuda_miner_with_status_0() {
    gpu_round("cuda");
}

#[test]
fn stop_on_stdin_ends_an_opencl_miner_with_status_0() {
    gpu_round("opencl");
}
