//! Hashrate measurements of the real `qubiqoin-miner` binary. Not tests:
//! every function here is `#[ignore]`d and only prints what it measured.
//!
//! ```text
//! cargo test --release -p qubiqoin-miner --test measure -- --ignored --nocapture --test-threads=1
//! ```
//!
//! How a figure is obtained: the miner runs against the mock node of
//! `common` in its `Hard` mode, which serves a real template of the
//! network (so the miner verifies it, builds the real dataset of the
//! network's parameters and hashes) with a difficulty no share can meet in
//! the time of the run. The miner then does nothing but search, and its own
//! `hashrate` events are read: hashes counted by the search loop over the
//! time spent in it. The first report after the start is left out (the GPU
//! launch size is still being tuned). Nothing is extrapolated.
//!
//! DEVNET parameters are an 8 MiB dataset; STANDARD parameters (testnet and
//! mainnet) are the real 2 GiB dataset. The two are not comparable: a small
//! dataset fits in the caches and hashes much faster.

mod common;

use common::{Miner, MockNode, Mode, payout_address, usable_devices};
use qubiqoin_core::Network;
use std::time::Duration;

/// A difficulty no share meets during a measurement.
const UNREACHABLE: u128 = 1 << 100;

struct Measured {
    backend: String,
    device: String,
    parameters: &'static str,
    dataset_bytes: u64,
    dataset_secs: f64,
    hashrate: f64,
    mining_secs: f64,
    reports: usize,
    stop_ms: u128,
}

impl Measured {
    fn print(&self) {
        println!(
            "MEASURED | {} | {} | {} | dataset {} MiB in {:.2} s | {:.3} MH/s over {:.1} s of search ({} reports) | stop {} ms",
            self.parameters,
            self.backend,
            self.device,
            self.dataset_bytes >> 20,
            self.dataset_secs,
            self.hashrate / 1e6,
            self.mining_secs,
            self.reports,
            self.stop_ms
        );
    }
}

/// Runs the miner on `backend` against a node of `network` and reads
/// `reports` hashrate reports of `interval` seconds each after the first.
fn measure(
    network: Network,
    backend: &str,
    device_index: Option<&str>,
    interval: u64,
    reports: usize,
    prepare_timeout: Duration,
) -> Measured {
    let node = MockNode::start(network, Mode::Hard(UNREACHABLE));
    let address = payout_address(network);
    let interval_text = interval.to_string();
    let mut args = vec![
        "--node",
        node.url.as_str(),
        "--address",
        address.as_str(),
        "--backend",
        backend,
        "--report-interval",
        interval_text.as_str(),
    ];
    if let Some(i) = device_index {
        args.extend(["--devices", i]);
    }
    let mut m = Miner::start(&args);
    let device = m.wait_for("device", Duration::from_secs(120), |v| {
        v["event"] == "device"
    });
    let dataset = m.wait_for("dataset", prepare_timeout, |v| v["event"] == "dataset");
    m.wait_state("mining", Duration::from_secs(60));
    let patience = Duration::from_secs(interval * 3 + 30);
    // The first report covers the start of the search.
    m.wait_for("the first hashrate report", patience, |v| {
        v["event"] == "hashrate"
    });
    let (mut hashes, mut secs) = (0u64, 0f64);
    for _ in 0..reports {
        let v = m.wait_for("a hashrate report", patience, |v| v["event"] == "hashrate");
        hashes += v["interval_hashes"].as_u64().unwrap();
        secs += v["interval_mining_secs"].as_f64().unwrap();
    }
    let took = m.stop(Duration::from_secs(15));
    assert_eq!(
        node.counters().submissions,
        0,
        "a share was found: not a pure search"
    );
    assert!(
        m.events_named("error").is_empty(),
        "{:?}",
        m.events_named("error")
    );
    let name = match device["backend"].as_str() {
        Some("cpu") => format!(
            "CPU, {} threads ({})",
            device["threads"],
            device["name"].as_str().unwrap_or("?")
        ),
        _ => format!(
            "{} (device {})",
            device["name"].as_str().unwrap_or("?"),
            device["index"]
        ),
    };
    Measured {
        backend: backend.to_string(),
        device: name,
        parameters: if network == Network::Devnet {
            "DEVNET"
        } else {
            "STANDARD"
        },
        dataset_bytes: dataset["dataset_bytes"].as_u64().unwrap(),
        dataset_secs: dataset["seconds"].as_f64().unwrap(),
        hashrate: hashes as f64 / secs,
        mining_secs: secs,
        reports,
        stop_ms: took.as_millis(),
    }
}

/// Every usable device of `backend`, as the index to pass to `--devices`.
fn gpu_indices(backend: &str) -> Vec<String> {
    usable_devices(backend)
        .iter()
        .map(|d| d["index"].to_string())
        .collect()
}

#[test]
#[ignore = "a measurement, not a test: run with --ignored --nocapture --test-threads=1"]
fn measure_devnet_parameters() {
    let minute = Duration::from_secs(60);
    measure(Network::Devnet, "cpu", None, 5, 3, minute).print();
    for backend in ["cuda", "opencl"] {
        let indices = gpu_indices(backend);
        if indices.is_empty() {
            println!("NOT RUN | DEVNET | {backend} | no usable device on this machine");
        }
        for i in indices {
            measure(Network::Devnet, backend, Some(&i), 5, 3, minute).print();
        }
    }
}

#[test]
#[ignore = "a measurement, not a test: builds the real 2 GiB dataset on the GPU"]
fn measure_standard_parameters_on_cuda() {
    match gpu_indices("cuda").first() {
        Some(i) => measure(
            Network::Testnet,
            "cuda",
            Some(i),
            5,
            4,
            Duration::from_secs(300),
        )
        .print(),
        None => println!("NOT RUN | STANDARD | cuda | no usable device on this machine"),
    }
}

#[test]
#[ignore = "a measurement, not a test: builds the real 2 GiB dataset on the GPU"]
fn measure_standard_parameters_on_opencl() {
    match gpu_indices("opencl").first() {
        Some(i) => measure(
            Network::Testnet,
            "opencl",
            Some(i),
            5,
            4,
            Duration::from_secs(300),
        )
        .print(),
        None => println!("NOT RUN | STANDARD | opencl | no usable device on this machine"),
    }
}

#[test]
#[ignore = "a measurement, not a test: builds the real 2 GiB dataset on the CPU"]
fn measure_standard_parameters_on_cpu() {
    measure(
        Network::Testnet,
        "cpu",
        None,
        5,
        4,
        Duration::from_secs(900),
    )
    .print();
}
