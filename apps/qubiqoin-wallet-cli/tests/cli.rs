//! The real `qubiqoin-wallet-cli` binary against real `qubiqoind` nodes and
//! the real miner on a loopback devnet.
//!
//! Three stories run side by side, each on a devnet of its own: payments
//! (new, mine, send, bump the fee, backup, restore, messages), Q-ID names
//! (commit, register, resolve, pay a name, update, renew, transfer, sell)
//! and a 2-of-3 multisignature across three wallet files with PSQTs. The
//! tests assert on what the stories recorded. Logical ports 42630 to 42659,
//! each a free port of its own (`devnet::port`). Needs
//! `cargo build --release -p qubiqoind -p qubiqoin-miner`.
//!
//! Every wallet here is made by the program under test with a TEST
//! password. The recovery phrases it writes go to files in the test's
//! working directory; nothing here prints one, and every output of the
//! program is searched for the words of every phrase.

#[path = "../../../crates/qubiqoin-client/tests/devnet/mod.rs"]
mod devnet;

use devnet::{Miner, Node, port_is_open, wait_agree, work_dir};
use qubiqoin_client::amount::parse_qbq;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// TEST password of every wallet file here. Not a secret.
const PASSWORD: &str = "TEST-cli-password-not-a-secret-7";
const COIN: u64 = 100_000_000;

/// A port of this file's range (see `devnet::port`).
fn port(p: u16) -> u16 {
    devnet::port(42630, p)
}

/// What one run of the program gave.
#[derive(Clone, Debug)]
struct Run {
    code: i32,
    stdout: String,
    stderr: String,
    json: Value,
}

impl Run {
    fn ok(&self) -> bool {
        self.code == 0
    }
    fn s(&self, key: &str) -> String {
        self.json[key].as_str().unwrap_or_default().to_string()
    }
    fn amount(&self, a: &str, b: &str) -> u64 {
        parse_qbq(self.json[a][b].as_str().unwrap_or("x")).unwrap_or(u64::MAX)
    }
    fn brief(&self) -> String {
        format!(
            "exit {}: {} {}",
            self.code,
            self.stdout.chars().take(300).collect::<String>(),
            self.stderr.chars().take(300).collect::<String>()
        )
    }
}

/// Every output of the program in every story, to be searched for secrets.
static OUTPUTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Every phrase file the program wrote.
static PHRASE_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// One wallet file and how the program is called for it.
#[derive(Clone)]
struct Cli {
    wallet: PathBuf,
    nodes: Vec<String>,
}

impl Cli {
    fn new(work: &Path, name: &str, node: &Node) -> Self {
        Self {
            wallet: work.join(format!("{name}.qbq")),
            nodes: vec![node.url()],
        }
    }

    fn raw(&self, args: &[&str], password: Option<&str>, extra: &[&str]) -> Run {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_qubiqoin-wallet-cli"));
        if !extra.contains(&"--network") {
            cmd.args(["--network", "devnet"]);
        }
        cmd.args(["--json", "--wallet"]).arg(&self.wallet);
        for n in &self.nodes {
            cmd.args(["--node", n]);
        }
        cmd.args(extra).args(args);
        cmd.env_remove("QUBIQOIN_WALLET_PASSWORD");
        if let Some(p) = password {
            cmd.env("QUBIQOIN_WALLET_PASSWORD", p);
        }
        // No terminal: standard input is empty, output is captured.
        cmd.stdin(std::process::Stdio::null());
        let out = cmd.output().expect("the wallet program runs");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        OUTPUTS.lock().unwrap().push(format!("{stdout}\n{stderr}"));
        Run {
            code: out.status.code().unwrap_or(-1),
            json: serde_json::from_str(&stdout).unwrap_or(Value::Null),
            stdout,
            stderr,
        }
    }

    /// Runs a command with the wallet's password in the environment.
    fn run(&self, args: &[&str]) -> Run {
        self.raw(args, Some(PASSWORD), &[])
    }

    /// Runs a command that must work.
    fn must(&self, args: &[&str]) -> Run {
        let r = self.run(args);
        assert!(r.ok(), "{args:?} failed: {}", r.brief());
        r
    }

    /// Creates the wallet with its phrase written to a file.
    fn create(&self) -> PathBuf {
        let phrase = self.wallet.with_extension("phrase");
        let r = self.must(&[
            "new",
            "--phrase-out",
            &phrase.to_string_lossy(),
            "--gap-limit",
            "3",
        ]);
        assert_eq!(r.s("network"), "devnet");
        PHRASE_FILES.lock().unwrap().push(phrase.clone());
        phrase
    }

    fn address(&self) -> String {
        self.must(&["address"]).s("address")
    }

    fn available(&self) -> u64 {
        self.must(&["balance"]).amount("balance", "available")
    }
}

#[derive(Debug, Default)]
struct Story {
    checks: BTreeMap<&'static str, Vec<(String, bool, String)>>,
    timings: Vec<(String, f64)>,
    seconds: f64,
    blocks: u64,
}

impl Story {
    fn check(&mut self, group: &'static str, what: &str, ok: bool, detail: impl ToString) {
        self.checks
            .entry(group)
            .or_default()
            .push((what.to_string(), ok, detail.to_string()));
    }
}

/// A devnet node with a miner that pays a wallet made by the program.
struct Env {
    work: PathBuf,
    node: Node,
    miner: Miner,
    /// The wallet the miner pays.
    a: Cli,
    started: Instant,
}

impl Env {
    /// `second`: a second wallet whose mining address the other miner
    /// process pays (so both wallets earn), or `None` to pay two mining
    /// addresses of the first.
    fn start(tag: &str, p2p: u16, api: u16, second: bool) -> (Self, Option<Cli>) {
        let started = Instant::now();
        let work = work_dir(&format!("cli-{tag}"));
        let node = Node::start(&work, "node", p2p, api, &[]);
        let a = Cli::new(&work, "wallet-a", &node);
        a.create();
        let pay_a = a.must(&["mining-address"]).s("address");
        let (pay_b, b) = if second {
            let b = Cli::new(&work, "wallet-b", &node);
            b.create();
            (b.must(&["mining-address"]).s("address"), Some(b))
        } else {
            (a.must(&["mining-address", "--rotate"]).s("address"), None)
        };
        let miner = Miner::start_pair(&work, "miner", &node.url(), &pay_a, &pay_b, 3);
        (
            Self {
                work,
                node,
                miner,
                a,
                started,
            },
            b,
        )
    }

    fn block(&mut self) {
        self.miner.mine(&self.node, 1);
    }

    /// Mines until `wallet` can spend at least `funds`.
    fn fund(&mut self, wallet: &Cli, funds: u64) {
        self.miner.mine_to(&self.node, 8);
        while wallet.available() < funds {
            assert!(
                self.node.height() < 70,
                "the wallet did not earn {funds} qubit"
            );
            self.block();
        }
    }

    /// Mines until the node reports `txid` as confirmed.
    fn confirm(&mut self, txid: &str) {
        let id: [u8; 32] = hex::decode(txid).expect("txid").try_into().expect("txid");
        for _ in 0..8 {
            self.block();
            if self
                .node
                .client()
                .tx(&id)
                .expect("tx")
                .is_some_and(|t| t.status == qubiqoin_client::TxStatus::Confirmed)
            {
                return;
            }
        }
        panic!("transaction {txid} was not confirmed");
    }

    fn finish(mut self, s: &mut Story, extra: &mut [&mut Node]) {
        s.blocks = self.node.height();
        let miner = self.miner.stop();
        let mut codes = vec![self.node.stop()];
        let mut ports = vec![self.node.p2p_port, self.node.api_port];
        for n in extra.iter_mut() {
            codes.push(n.stop());
            ports.extend([n.p2p_port, n.api_port]);
        }
        std::thread::sleep(Duration::from_millis(300));
        s.check(
            "processes",
            "every process stopped with exit code 0 and no port is left open",
            miner == Some(0)
                && codes.iter().all(|c| *c == Some(0))
                && !ports.into_iter().any(port_is_open),
            format!("miner {miner:?}, nodes {codes:?}"),
        );
        s.seconds = self.started.elapsed().as_secs_f64();
    }
}

// ---------------------------------------------------------------------------
// Story P: a new wallet, mining to it, payments, fee bump, backup, restore.
// ---------------------------------------------------------------------------

fn run_payments() -> Story {
    let mut s = Story::default();
    let work0 = work_dir("cli-new");
    // Before any node: what `new` refuses.
    let probe = Cli {
        wallet: work0.join("probe.qbq"),
        nodes: vec!["http://127.0.0.1:9".into()],
    };
    let r = probe.run(&["new", "--birthday", "0"]);
    s.check(
        "new",
        "without a terminal and without --phrase-out nothing is created",
        !r.ok() && r.stderr.contains("--phrase-out") && !probe.wallet.exists(),
        r.brief(),
    );
    let r = probe.raw(
        &[
            "new",
            "--birthday",
            "0",
            "--phrase-out",
            &work0.join("p.txt").to_string_lossy(),
        ],
        None,
        &[],
    );
    s.check(
        "new",
        "without a terminal and without the password variable nothing is created",
        !r.ok() && !probe.wallet.exists() && !work0.join("p.txt").exists(),
        r.brief(),
    );
    let r = probe.run(&["balance"]);
    s.check(
        "new",
        "a command for a wallet file that does not exist says so",
        !r.ok() && r.stderr.contains("no wallet file"),
        r.brief(),
    );
    let r = probe.raw(
        &["new", "--phrase-out", "x"],
        Some(PASSWORD),
        &["--network", "mainnet"],
    );
    s.check(
        "new",
        "mainnet is refused: it has no genesis block yet",
        !r.ok() && r.stderr.contains("not been launched"),
        r.brief(),
    );

    let (mut e, _) = Env::start("payments", port(42630), port(42631), false);
    let a = e.a.clone();
    let phrase_a = a.wallet.with_extension("phrase");
    let phrase_text = std::fs::read_to_string(&phrase_a).unwrap_or_default();
    s.check(
        "new",
        "the phrase file holds 24 numbered words and only its owner can read it",
        phrase_text.lines().count() == 24
            && phrase_text
                .lines()
                .next()
                .is_some_and(|l| l.starts_with("1. "))
            && qubiqoin_client::private_file::is_private(&phrase_a),
        "",
    );
    let r = a.run(&[
        "new",
        "--phrase-out",
        &work0.join("again.txt").to_string_lossy(),
    ]);
    s.check(
        "new",
        "an existing wallet file is never overwritten",
        !r.ok() && r.stderr.contains("exists already") && !work0.join("again.txt").exists(),
        r.brief(),
    );
    let r = a.raw(&["balance"], Some("TEST-wrong-password"), &[]);
    s.check(
        "new",
        "a wrong password is refused",
        !r.ok() && r.stderr.contains("wrong password"),
        r.brief(),
    );
    let r = a.raw(&["balance"], None, &[]);
    s.check(
        "new",
        "without a terminal and without the password variable a command stops",
        !r.ok() && r.stderr.contains("QUBIQOIN_WALLET_PASSWORD"),
        r.brief(),
    );

    // Mine to the wallet with the real miner; wait for a matured reward.
    e.fund(&a, 2 * COIN);
    let balance = a.must(&["balance"]);
    s.check(
        "mining",
        "rewards mined by the real miner arrive and mature",
        balance.amount("balance", "available") >= 2 * COIN,
        balance.stdout.clone(),
    );
    let history = a.must(&["history"]);
    s.check(
        "mining",
        "the history shows mined rewards",
        history.json["transactions"]
            .as_array()
            .is_some_and(|t| t.iter().any(|x| x["kind"] == "mined")),
        "",
    );
    let info = a.must(&["info"]);
    s.check(
        "node",
        "one node on this computer is the local full node mode",
        info.json["node"]["mode"] == "local full node"
            && info.json["node"]["nodes_agreeing"] == 1
            && info.json["node"]["how_far_answers_are_verified"]["unspent_outputs"]
                .as_str()
                .is_some_and(|t| t.contains("own full node")),
        info.stdout.chars().take(600).collect::<String>(),
    );
    let light = a.raw(&["sync"], Some(PASSWORD), &["--light"]);
    s.check(
        "node",
        "--light verifies the same node as a light client does",
        light.ok() && light.s("mode").contains("light client"),
        light.brief(),
    );

    // A second wallet receives a payment.
    let b = Cli::new(&e.work, "wallet-b", &e.node);
    b.create();
    let b_address = b.address();
    let r = a.run(&["send", &b_address, "1.0"]);
    s.check(
        "send",
        "without a terminal a payment needs --yes",
        !r.ok() && r.stderr.contains("--yes"),
        r.brief(),
    );
    for (what, amount) in [
        ("nine fractional digits", "0.123456789"),
        ("an exponent", "1e-8"),
        ("more than the supply", "21000001"),
        ("zero", "0"),
        ("a comma", "1,5"),
    ] {
        let r = a.run(&["send", &b_address, amount, "--yes"]);
        s.check(
            "send",
            &format!("an amount with {what} is refused"),
            !r.ok(),
            r.brief(),
        );
    }
    let r = a.run(&["send", "dqbq1notanaddress", "1.0", "--yes"]);
    s.check("send", "an invalid address is refused", !r.ok(), r.brief());
    let r = a.run(&[
        "send",
        &b_address,
        "1.0",
        "--yes",
        "--max-fee",
        "0.00000100",
    ]);
    s.check(
        "send",
        "a fee above --max-fee is refused",
        !r.ok() && r.stderr.contains("ceiling"),
        r.brief(),
    );
    let r = a.run(&["send", &b_address, "20000000", "--yes"]);
    s.check(
        "send",
        "more than the wallet has is refused",
        !r.ok() && r.stderr.contains("insufficient"),
        r.brief(),
    );
    let before = a.available();
    let started = Instant::now();
    let sent = a.must(&["send", &b_address, "1.0", "--yes"]);
    s.timings.push((
        format!("send with {} input(s)", sent.json["inputs"]),
        started.elapsed().as_secs_f64(),
    ));
    let txid = sent.s("txid");
    let fee = parse_qbq(&sent.s("fee")).unwrap_or(0);
    s.check(
        "send",
        "send shows the complete address, the fee and the txid",
        txid.len() == 64
            && sent.s("to") == b_address
            && fee > 0
            && sent.s("amount") == "1.00000000",
        sent.stdout.clone(),
    );
    let pending = a.must(&["history"]);
    s.check(
        "send",
        "the payment is in the history as unconfirmed",
        pending.json["transactions"][0]["txid"] == txid.as_str()
            && pending.json["transactions"][0]["status"] == "unconfirmed",
        "",
    );

    // Bump the fee of the unconfirmed payment.
    let r = a.run(&["bump-fee", &txid, "--yes"]);
    s.check("bump", "bump-fee needs a fee rate", !r.ok(), r.brief());
    let r = a.run(&["bump-fee", &txid, "--fee-rate", "0.00001", "--yes"]);
    s.check(
        "bump",
        "a replacement that does not pay more is refused",
        !r.ok() && r.stderr.contains("not more"),
        r.brief(),
    );
    let bumped = a.must(&["bump-fee", &txid, "--fee-rate", "0.00003", "--yes"]);
    let txid2 = bumped.s("txid");
    let fee2 = parse_qbq(&bumped.s("fee")).unwrap_or(0);
    s.check(
        "bump",
        "bump-fee sends a replacement with a higher fee",
        txid2.len() == 64 && txid2 != txid && fee2 > fee && bumped.s("replaces") == txid,
        bumped.stdout.clone(),
    );
    let mempool = e.node.client().mempool().expect("mempool");
    s.check(
        "bump",
        "the node's mempool holds the replacement and not the original",
        mempool.txs.len() == 1 && hex::encode(mempool.txs[0].txid) == txid2,
        format!("{} transactions", mempool.txs.len()),
    );
    e.confirm(&txid2);
    let after = a.must(&["history"]);
    let statuses: Vec<(String, String)> = after.json["transactions"]
        .as_array()
        .map(|t| {
            t.iter()
                .map(|x| {
                    (
                        x["txid"].as_str().unwrap_or("").to_string(),
                        x["status"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    s.check(
        "bump",
        "after a block the replacement is confirmed and the original is not",
        statuses.contains(&(txid2.clone(), "confirmed".into()))
            && !statuses.contains(&(txid.clone(), "confirmed".into())),
        format!("{statuses:?}"),
    );
    s.check(
        "send",
        "the second wallet sees exactly the payment",
        b.available() == COIN,
        b.available(),
    );
    let spent = before.saturating_sub(a.available());
    s.check(
        "send",
        "the sender paid the amount and the fee of the replacement (and earned rewards meanwhile)",
        a.must(&["history"]).json["transactions"]
            .as_array()
            .is_some_and(|t| {
                t.iter().any(|x| {
                    x["txid"] == txid2.as_str()
                        && x["kind"] == "sent"
                        && x["fee"] == bumped.json["fee"]
                })
            }),
        spent,
    );

    // Several payments in one transaction.
    let r = a.run(&["send-many", &b_address, "--yes"]);
    s.check(
        "send",
        "send-many refuses a payment that is not address=amount",
        !r.ok(),
        r.brief(),
    );
    let b_second = b.address();
    let many = a.must(&[
        "send-many",
        &format!("{b_address}=0.10000000"),
        &format!("{b_second}=0.25"),
        "--yes",
    ]);
    e.confirm(&many.s("txid"));
    s.check(
        "send",
        "send-many pays every address in one transaction",
        many.s("txid").len() == 64 && b.available() == COIN + 35_000_000,
        format!("{} / {}", many.stdout, b.available()),
    );

    // Two nodes: both are asked and compared.
    let mut second = Node::start(&e.work, "node-2", port(42632), port(42633), &[port(42630)]);
    assert!(
        wait_agree(&[&e.node, &second], Duration::from_secs(60)),
        "nodes agree"
    );
    let both = Cli {
        wallet: a.wallet.clone(),
        nodes: vec![e.node.url(), second.url()],
    };
    let r = both.must(&["sync"]);
    s.check(
        "node",
        "two nodes: light-client verification, and both agree on the tip",
        r.s("mode").contains("light client") && r.json["nodes_agreeing"] == 2,
        r.stdout.chars().take(500).collect::<String>(),
    );
    let down = Cli {
        wallet: a.wallet.clone(),
        nodes: vec!["http://127.0.0.1:9".into()],
    };
    let r = down.run(&["sync"]);
    s.check(
        "node",
        "a node that does not answer is an error, not an empty wallet",
        !r.ok() && r.stderr.contains("no node answered"),
        r.brief(),
    );

    // utxos, backup, messages.
    let utxos = a.must(&["utxos"]);
    s.check(
        "wallet",
        "utxos lists outputs with outpoint, amount, address and whether they can be spent",
        utxos.json["outputs"].as_array().is_some_and(|o| {
            !o.is_empty()
                && o.iter().all(|x| {
                    x["outpoint"].as_str().is_some_and(|p| p.contains(':'))
                        && x["amount"].is_string()
                        && x["spendable"].is_boolean()
                })
        }),
        "",
    );
    let backup = e.work.join("wallet-a-backup.qbq");
    let r = a.must(&["backup", &backup.to_string_lossy()]);
    let from_backup = Cli {
        wallet: backup.clone(),
        nodes: a.nodes.clone(),
    };
    s.check(
        "wallet",
        "a backup opens with the wallet's password and holds the same wallet",
        r.ok() && from_backup.available() == a.available(),
        r.brief(),
    );
    let r = a.run(&["backup", &backup.to_string_lossy()]);
    s.check(
        "wallet",
        "a backup never overwrites a file",
        !r.ok(),
        r.brief(),
    );
    // A signed message is about 50,000 characters (two post-quantum
    // signatures and the keys): it travels in a file.
    let message_file = e.work.join("login.signed");
    let signed = a.must(&[
        "sign-message",
        "--domain",
        "example.org",
        "--nonce",
        "nonce12345678",
        "--statement",
        "Sign in to example.org",
        "--out",
        &message_file.to_string_lossy(),
    ]);
    let message = format!("@{}", message_file.display());
    let verify = |domain: &str, nonce: &str| {
        probe.raw(
            &[
                "verify-message",
                &message,
                "--domain",
                domain,
                "--nonce",
                nonce,
            ],
            None,
            &[],
        )
    };
    let good = verify("example.org", "nonce12345678");
    s.check(
        "wallet",
        "a signed message verifies for its domain and nonce, without a wallet",
        good.ok() && good.json["valid"] == true && good.s("address") == signed.s("address"),
        good.brief(),
    );
    s.check(
        "wallet",
        "a signed message does not verify for another domain or another nonce",
        !verify("evil.example", "nonce12345678").ok()
            && !verify("example.org", "nonce87654321").ok(),
        "",
    );

    // Restore from the phrase: a new file finds everything on the node.
    let restored = Cli::new(&e.work, "wallet-a-restored", &e.node);
    let r = restored.must(&[
        "restore",
        "--phrase-file",
        &phrase_a.to_string_lossy(),
        "--gap-limit",
        "3",
    ]);
    s.check(
        "restore",
        "restore makes a wallet with the same identity",
        r.s("wallet_id") == a.must(&["info"]).s("wallet_id"),
        r.brief(),
    );
    let (original, found) = (a.must(&["balance"]), restored.must(&["balance"]));
    let outputs = |c: &Cli| -> Vec<String> {
        let mut v: Vec<String> = c.must(&["utxos"]).json["outputs"]
            .as_array()
            .map(|o| {
                o.iter()
                    .map(|x| format!("{}={}", x["outpoint"], x["amount"]))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    };
    s.check(
        "restore",
        "the restored wallet finds the same balance and the same outputs on the node",
        original.json["balance"] == found.json["balance"]
            && original.json["height"] == found.json["height"]
            && outputs(&a) == outputs(&restored),
        format!("{} vs {}", original.stdout, found.stdout),
    );
    let bad = e.work.join("bad-phrase.txt");
    std::fs::write(&bad, "one two three").expect("file");
    let r = Cli::new(&e.work, "never", &e.node).run(&[
        "restore",
        "--phrase-file",
        &bad.to_string_lossy(),
    ]);
    s.check(
        "restore",
        "a phrase that is not one is refused without repeating it",
        !r.ok() && !r.stderr.contains("three") && !e.work.join("never.qbq").exists(),
        r.brief(),
    );
    e.finish(&mut s, &mut [&mut second]);
    s
}

// ---------------------------------------------------------------------------
// Story N: Q-ID names.
// ---------------------------------------------------------------------------

fn run_names() -> Story {
    let mut s = Story::default();
    let (mut e, b) = Env::start("names", port(42640), port(42641), true);
    let a = e.a.clone();
    let b = b.expect("second wallet");
    e.fund(&a, 4 * COIN + COIN / 2);
    e.fund(&b, COIN);
    let name = "alice-cli";

    let r = a.run(&["name", "commit", "Bad Name", "--yes"]);
    s.check("names", "an invalid name is refused", !r.ok(), r.brief());
    let r = a.run(&["name", "register", name, "--yes"]);
    s.check(
        "names",
        "registering without a pre-commitment is refused",
        !r.ok() && r.stderr.contains("pre-commitment"),
        r.brief(),
    );
    let r = a.must(&["name", "resolve", name]);
    s.check(
        "names",
        "a name nobody registered resolves to nothing",
        r.s("state") == "available" && r.json["address"].is_null(),
        r.stdout.clone(),
    );
    let r = b.run(&["send", "alice-cli.q", "0.5", "--yes"]);
    s.check(
        "names",
        "a payment to a name that is not registered is refused",
        !r.ok() && r.stderr.contains("not registered"),
        r.brief(),
    );
    let commit = a.must(&["name", "commit", name, "--yes"]);
    e.confirm(&commit.s("txid"));
    let list = a.must(&["name", "list"]);
    let from = list.json["open_commitments"][0]["register_from"]
        .as_u64()
        .unwrap_or(0);
    // The miner may have found one block more than asked for; the refusal
    // can only be seen while the pre-commitment is still too young.
    if e.node.height() + 1 < from {
        let r = a.run(&["name", "register", name, "--yes"]);
        s.check(
            "names",
            "registering before the pre-commitment is old enough is refused",
            !r.ok() && r.stderr.contains("matures"),
            r.brief(),
        );
    }
    s.check(
        "names",
        "the open pre-commitment is listed with the height the registration can start",
        list.json["open_commitments"][0]["name"] == "alice-cli.q"
            && list.json["open_commitments"][0]["register_from"].is_u64(),
        list.stdout.clone(),
    );
    // ---- A pre-commitment binds the address the name will resolve to ----
    // A third wallet commits a name for a target that is not its owner.
    let c = Cli::new(&e.work, "wallet-c", &e.node);
    c.create();
    let c_address = c.address();
    let shop_target = c.address();
    let funded = a.must(&["send", &c_address, "1.3", "--yes"]);
    e.confirm(&funded.s("txid"));
    let r = c.run(&[
        "name",
        "commit",
        "shop-cli",
        "--target",
        "dqbq1notanaddress",
        "--yes",
    ]);
    s.check(
        "names",
        "name commit --target with something that is not an address is refused",
        !r.ok()
            && c.must(&["name", "list"]).json["open_commitments"]
                .as_array()
                .is_some_and(Vec::is_empty),
        r.brief(),
    );
    let shop_commit = c.must(&[
        "name",
        "commit",
        "shop-cli",
        "--target",
        &shop_target,
        "--yes",
    ]);
    e.confirm(&shop_commit.s("txid"));
    while e.node.height() + 1 < from {
        e.block();
    }
    let registered = a.must(&["name", "register", name, "--yes"]);
    s.check(
        "names",
        "the registration pays the name fee of 1 QBQ",
        registered.s("name_fee") == "1.00000000" && registered.s("txid").len() == 64,
        registered.stdout.clone(),
    );
    e.confirm(&registered.s("txid"));
    let shop_from = c.must(&["name", "list"]).json["open_commitments"][0]["register_from"]
        .as_u64()
        .unwrap_or(0);
    while e.node.height() + 1 < shop_from {
        e.block();
    }
    let r = c.run(&[
        "name", "register", "shop-cli", "--target", &c_address, "--yes",
    ]);
    s.check(
        "names",
        "registering for another target than the pre-commitment was made for is refused",
        !r.ok() && r.stderr.contains("another target"),
        r.brief(),
    );
    let shop = c.must(&["name", "register", "shop-cli", "--yes"]);
    e.confirm(&shop.s("txid"));
    let resolved = a.must(&["name", "resolve", "shop-cli"]);
    s.check(
        "names",
        "a name committed with --target resolves to that target, which is not its owner",
        resolved.s("state") == "active"
            && resolved.s("address") == shop_target
            && resolved.s("owner") != shop_target,
        resolved.stdout.clone(),
    );
    let list = a.must(&["name", "list"]);
    let owner = list.json["names"][0]["owner"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "names",
        "the wallet owns the name and it is active",
        list.json["names"][0]["name"] == "alice-cli.q"
            && list.json["names"][0]["state"] == "active"
            && list.json["names"][0]["target"] == owner.as_str(),
        list.stdout.clone(),
    );
    let resolved = b.must(&["name", "resolve", name]);
    s.check(
        "names",
        "another wallet resolves the name to the owner's address",
        resolved.s("state") == "active"
            && resolved.s("address") == owner
            && resolved.s("verification").contains("own full node"),
        resolved.stdout.clone(),
    );
    let light = b.raw(&["name", "resolve", name], Some(PASSWORD), &["--light"]);
    s.check(
        "names",
        "as a light client the name is verified through the committed filters",
        light.s("address") == owner && light.s("verification").contains("CurrentSinceRecord"),
        light.stdout.clone(),
    );
    let before = a.available();
    let paid = b.must(&["send", "alice-cli.q", "0.5", "--yes"]);
    s.check(
        "names",
        "a payment to the name shows the address it resolved to",
        paid.s("to") == owner && paid.s("name") == "alice-cli.q",
        paid.stdout.clone(),
    );
    e.confirm(&paid.s("txid"));
    s.check(
        "names",
        "the owner of the name received the payment",
        a.available() >= before + COIN / 2,
        format!("{} -> {}", before, a.available()),
    );

    // Update, renew, transfer.
    let b_address = b.address();
    let updated = a.must(&["name", "update", name, "--target", &b_address, "--yes"]);
    e.confirm(&updated.s("txid"));
    let resolved = a.must(&["name", "resolve", name]);
    s.check(
        "names",
        "after an update the name resolves to the new address",
        resolved.s("address") == b_address && resolved.s("owner") == owner,
        resolved.stdout.clone(),
    );
    let expiry = a.must(&["name", "list"]).json["names"][0]["expiry"]
        .as_u64()
        .unwrap_or(0);
    let renewed = a.must(&["name", "renew", name, "--yes"]);
    e.confirm(&renewed.s("txid"));
    let after = a.must(&["name", "list"]).json["names"][0]["expiry"]
        .as_u64()
        .unwrap_or(0);
    s.check(
        "names",
        "a renewal moves the expiry one period (60 blocks on devnet) further",
        renewed.s("name_fee") == "1.00000000" && after == expiry + 60,
        format!("{expiry} -> {after}"),
    );
    let moved = a.must(&["name", "transfer", name, &b_address, "--yes"]);
    e.confirm(&moved.s("txid"));
    let (a_list, b_list) = (a.must(&["name", "list"]), b.must(&["name", "list"]));
    s.check(
        "names",
        "after a transfer the other wallet owns the name",
        a_list.json["names"].as_array().is_some_and(Vec::is_empty)
            && b_list.json["names"][0]["name"] == "alice-cli.q"
            && b_list.json["names"][0]["owner"] == b_address.as_str(),
        format!("{} {}", a_list.stdout, b_list.stdout),
    );

    // The atomic sale: the owner offers, the buyer completes.
    let offer = e.work.join("offer.psqt");
    let offered = b.must(&[
        "name",
        "offer",
        name,
        "0.3",
        "--out",
        &offer.to_string_lossy(),
    ]);
    s.check(
        "names",
        "an offer is a PSQT with the owner's signature",
        offered.s("price") == "0.30000000" && offer.is_file(),
        offered.stdout.chars().take(300).collect::<String>(),
    );
    let r = a.run(&[
        "name",
        "accept",
        &offer.to_string_lossy(),
        "--max-price",
        "0.2",
        "--yes",
    ]);
    s.check(
        "names",
        "an offer above the agreed price is refused",
        !r.ok() && r.stderr.contains("more than"),
        r.brief(),
    );
    let b_before = b.available();
    let bought = a.must(&[
        "name",
        "accept",
        &offer.to_string_lossy(),
        "--max-price",
        "0.3",
        "--yes",
    ]);
    e.confirm(&bought.s("txid"));
    let a_list = a.must(&["name", "list"]);
    s.check(
        "names",
        "the sale moved the name to the buyer and the price to the seller, in one transaction",
        a_list.json["names"][0]["name"] == "alice-cli.q"
            && b.must(&["name", "list"]).json["names"]
                .as_array()
                .is_some_and(Vec::is_empty)
            && b.available() >= b_before + 30_000_000,
        a_list.stdout.clone(),
    );

    // Restore: the phrase alone finds the name and the coins.
    let restored = Cli::new(&e.work, "wallet-a-restored", &e.node);
    restored.must(&[
        "restore",
        "--phrase-file",
        &a.wallet.with_extension("phrase").to_string_lossy(),
        "--gap-limit",
        "3",
    ]);
    let found = restored.must(&["name", "list"]);
    s.check(
        "restore",
        "a wallet restored from the phrase finds its name and its balance on the node",
        found.json["names"][0]["name"] == "alice-cli.q"
            && found.json["names"][0]["state"] == "active"
            && restored.must(&["balance"]).json["balance"] == a.must(&["balance"]).json["balance"],
        found.stdout.clone(),
    );
    e.finish(&mut s, &mut []);
    s
}

// ---------------------------------------------------------------------------
// Story M: a 2-of-3 multisignature across three wallet files.
// ---------------------------------------------------------------------------

fn run_multisig() -> Story {
    let mut s = Story::default();
    let (mut e, _) = Env::start("multisig", port(42650), port(42651), false);
    let w1 = e.a.clone();
    let w2 = Cli::new(&e.work, "wallet-2", &e.node);
    let w3 = Cli::new(&e.work, "wallet-3", &e.node);
    w2.create();
    w3.create();
    e.fund(&w1, 2 * COIN);

    // Every participant contributes one key.
    let keys: Vec<String> = [&w1, &w2, &w3]
        .iter()
        .map(|w| w.must(&["descriptor", "key"]).s("key_id"))
        .collect();
    let built = w1.must(&["descriptor", "multi", "2", &keys[2], &keys[0], &keys[1]]);
    let descriptor = built.s("descriptor");
    let address = built.s("address");
    s.check(
        "multisig",
        "three key ids make one descriptor and one address, whatever their order",
        descriptor.contains("multi(2,")
            && w2
                .must(&["descriptor", "multi", "2", &keys[0], &keys[1], &keys[2]])
                .s("descriptor")
                == descriptor,
        descriptor.clone(),
    );
    let r = w1.run(&["descriptor", "multi", "4", &keys[0], &keys[1], &keys[2]]);
    s.check(
        "multisig",
        "a threshold above the number of keys is refused",
        !r.ok(),
        r.brief(),
    );
    let r = w1.run(&[
        "descriptor",
        "import",
        &descriptor.replace("multi(2", "multi(1"),
    ]);
    s.check(
        "multisig",
        "a descriptor that was changed is refused (its checksum no longer fits)",
        !r.ok(),
        r.brief(),
    );
    // The first wallet imports without confirming a backup: it may not pay
    // in yet.
    let imported = w1.must(&["descriptor", "import", &descriptor, "--label", "cold"]);
    s.check(
        "multisig",
        "import finds the wallet's own key in the descriptor",
        imported.s("address") == address
            && imported.json["own_keys"] == 1
            && imported.json["backup_confirmed"] == false,
        imported.stdout.clone(),
    );
    let r = w1.run(&["send", &address, "1.0", "--yes"]);
    s.check(
        "multisig",
        "the wallet does not pay into a contract whose descriptor is not backed up",
        !r.ok() && r.stderr.contains("backed up"),
        r.brief(),
    );
    for w in [&w1, &w2, &w3] {
        let r = w.must(&[
            "descriptor",
            "import",
            &descriptor,
            "--label",
            "cold",
            "--backed-up",
        ]);
        assert_eq!(r.s("address"), address);
    }
    let exported = w3.must(&["descriptor", "export", &address]);
    s.check(
        "multisig",
        "export returns the descriptor that was imported",
        exported.s("descriptor") == descriptor,
        exported.stdout.clone(),
    );
    let funded = w1.must(&["send", &address, "1.0", "--yes"]);
    e.confirm(&funded.s("txid"));
    let listed = w2.must(&["sync"]);
    let contracts = w2.must(&["descriptor", "list"]);
    let outpoint = contracts.json["contracts"][0]["outputs"][0]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "multisig",
        "every participant sees the contract's coins after a scan",
        contracts.json["contracts"][0]["balance"] == "1.00000000"
            && outpoint.starts_with(&funded.s("txid"))
            && listed.amount("balance", "locked_in_contracts") == COIN,
        contracts.stdout.clone(),
    );

    // Wallet 2 builds the spend; wallets 2 and 3 sign copies; the copies
    // are combined; wallet 1 checks and broadcasts.
    let destination = w3.address();
    let unsigned = e.work.join("spend.psqt");
    let created = w2.must(&[
        "psqt",
        "create",
        "--spend",
        &outpoint,
        "--to",
        &destination,
        "--out",
        &unsigned.to_string_lossy(),
    ]);
    s.check(
        "multisig",
        "psqt create builds an unsigned spend of the contract output",
        created.json["complete"] == false
            && created.json["inputs"][0]["required"] == 2
            && created.json["inputs"][0]["keys"] == 3
            && created.json["outputs"][0]["address"] == destination.as_str(),
        created.stdout.chars().take(500).collect::<String>(),
    );
    let (copy_a, copy_b, combined) = (
        e.work.join("signed-by-2.psqt"),
        e.work.join("signed-by-3.psqt"),
        e.work.join("combined.psqt"),
    );
    let r = w2.run(&[
        "psqt",
        "sign",
        &unsigned.to_string_lossy(),
        "--out",
        &copy_a.to_string_lossy(),
    ]);
    s.check(
        "multisig",
        "without a terminal signing needs --yes",
        !r.ok(),
        r.brief(),
    );
    let started = Instant::now();
    let signed_a = w2.must(&[
        "psqt",
        "sign",
        &unsigned.to_string_lossy(),
        "--out",
        &copy_a.to_string_lossy(),
        "--yes",
    ]);
    s.timings.push((
        "psqt sign, one signature".into(),
        started.elapsed().as_secs_f64(),
    ));
    // Wallet 3 signs on a computer that is never online.
    let signed_b = w3.raw(
        &[
            "psqt",
            "sign",
            &unsigned.to_string_lossy(),
            "--out",
            &copy_b.to_string_lossy(),
            "--yes",
        ],
        Some(PASSWORD),
        &["--offline"],
    );
    s.check(
        "multisig",
        "each of two participants adds one signature; one of them offline",
        signed_a.json["signatures_added"] == 1
            && signed_a.json["complete"] == false
            && signed_b.ok()
            && signed_b.json["signatures_added"] == 1
            && signed_b.json["inputs_not_checked_against_the_chain"]
                .as_array()
                .is_some_and(|v| v.len() == 1),
        format!("{} {}", signed_a.brief(), signed_b.brief()),
    );
    let inspected = w1.must(&["psqt", "inspect", &copy_a.to_string_lossy()]);
    s.check(
        "multisig",
        "psqt inspect shows one of two signatures and what the wallet would do",
        inspected.json["inputs"][0]["signed"] == 1
            && inspected.json["complete"] == false
            && inspected.json["this_wallet"]["would_sign_inputs"]
                .as_array()
                .is_some_and(|v| v.len() == 1),
        inspected.stdout.chars().take(600).collect::<String>(),
    );
    let r = w1.run(&["psqt", "broadcast", &copy_a.to_string_lossy()]);
    s.check(
        "multisig",
        "a PSQT with one of two signatures is not broadcast",
        !r.ok(),
        r.brief(),
    );
    let merged = w1.must(&[
        "psqt",
        "combine",
        &copy_a.to_string_lossy(),
        &copy_b.to_string_lossy(),
        "--out",
        &combined.to_string_lossy(),
    ]);
    s.check(
        "multisig",
        "psqt combine merges the two signatures: complete",
        merged.json["complete"] == true && merged.json["inputs"][0]["signed"] == 2,
        merged.stdout.chars().take(300).collect::<String>(),
    );
    let checked = w1.must(&["psqt", "finalize", &combined.to_string_lossy()]);
    s.check(
        "multisig",
        "psqt finalize validates the transaction with the consensus code",
        checked.json["valid"] == true
            && checked.json["size"].as_u64().is_some_and(|n| n > 74_000)
            && checked.s("hex").len() > 148_000,
        checked.stdout.chars().take(200).collect::<String>(),
    );
    let sent = w1.must(&["psqt", "broadcast", &combined.to_string_lossy()]);
    e.confirm(&sent.s("txid"));
    let fee = parse_qbq(&sent.s("fee")).unwrap_or(0);
    w2.must(&["sync"]);
    s.check(
        "multisig",
        "after the broadcast the contract is empty and the destination has the coins less the fee",
        w3.available() == COIN - fee
            && w2.must(&["descriptor", "list"]).json["contracts"][0]["balance"] == "0.00000000",
        format!("fee {fee}, wallet 3 has {}", w3.available()),
    );
    let r = w1.run(&["psqt", "broadcast", &combined.to_string_lossy()]);
    s.check(
        "multisig",
        "the same transaction cannot be sent twice",
        !r.ok(),
        r.brief(),
    );

    // A PSQT of the wallet's own coins: create, sign, broadcast.
    let own = e.work.join("own.psqt");
    let made = w1.must(&[
        "psqt",
        "create",
        "--to",
        &destination,
        "--amount",
        "0.25",
        "--out",
        &own.to_string_lossy(),
    ]);
    let r = w1.run(&["psqt", "create", "--to", &destination]);
    s.check(
        "psqt",
        "psqt create needs --amount or --spend",
        !r.ok(),
        r.brief(),
    );
    let signed = w1.must(&["psqt", "sign", &own.to_string_lossy(), "--yes"]);
    let sent = w1.must(&["psqt", "broadcast", &own.to_string_lossy()]);
    e.confirm(&sent.s("txid"));
    s.check(
        "psqt",
        "a payment made as a PSQT arrives",
        made.json["complete"] == false
            && signed.json["complete"] == true
            && w3.available() == COIN - fee + 25_000_000,
        w3.available(),
    );
    let garbage = e.work.join("garbage.psqt");
    std::fs::write(&garbage, "not a psqt").expect("file");
    let r = w1.run(&["psqt", "inspect", &garbage.to_string_lossy()]);
    s.check(
        "psqt",
        "a file that is not a PSQT is refused",
        !r.ok(),
        r.brief(),
    );
    e.finish(&mut s, &mut []);
    s
}

// ---------------------------------------------------------------------------

type Slot = OnceLock<Result<Story, String>>;

fn story(slot: &'static Slot, run: fn() -> Story) -> &'static Story {
    let s = slot.get_or_init(|| {
        std::panic::catch_unwind(run).map_err(|e| {
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "the story panicked".into())
        })
    });
    match s {
        Ok(s) => s,
        Err(e) => panic!("the story failed: {e}"),
    }
}

fn payments() -> &'static Story {
    static S: Slot = OnceLock::new();
    story(&S, run_payments)
}

fn names() -> &'static Story {
    static S: Slot = OnceLock::new();
    story(&S, run_names)
}

fn multisig() -> &'static Story {
    static S: Slot = OnceLock::new();
    story(&S, run_multisig)
}

fn group(s: &Story, name: &str) {
    let checks = s
        .checks
        .get(name)
        .unwrap_or_else(|| panic!("no checks were recorded for {name}"));
    let mut failed = Vec::new();
    for (what, ok, detail) in checks {
        println!("[{}] {name}: {what}", if *ok { "PASS" } else { "FAIL" });
        if !ok {
            failed.push(format!("{what}: {detail}"));
        }
    }
    assert!(failed.is_empty(), "{name}:\n{}", failed.join("\n"));
}

#[test]
fn new_wallet_and_its_phrase() {
    group(payments(), "new");
}

#[test]
fn mining_to_the_wallet_with_the_real_miner() {
    group(payments(), "mining");
}

#[test]
fn node_modes_and_several_nodes() {
    group(payments(), "node");
}

#[test]
fn send_to_a_second_wallet() {
    let s = payments();
    group(s, "send");
    for (what, seconds) in &s.timings {
        println!("{what}: {seconds:.2} s (the whole command, with opening and saving the wallet)");
    }
}

#[test]
fn bump_the_fee_of_an_unconfirmed_send() {
    group(payments(), "bump");
}

#[test]
fn utxos_backup_and_signed_messages() {
    group(payments(), "wallet");
}

#[test]
fn restore_from_the_phrase_finds_everything() {
    group(payments(), "restore");
    group(names(), "restore");
}

#[test]
fn name_commit_register_resolve_and_pay() {
    group(names(), "names");
}

#[test]
fn two_of_three_multisig_across_three_wallet_files() {
    let s = multisig();
    group(s, "multisig");
    for (what, seconds) in &s.timings {
        println!("{what}: {seconds:.2} s");
    }
}

#[test]
fn psqt_of_the_wallets_own_coins() {
    group(multisig(), "psqt");
}

#[test]
fn every_process_stops() {
    for (name, s) in [
        ("payments", payments()),
        ("names", names()),
        ("multisig", multisig()),
    ] {
        group(s, "processes");
        println!(
            "story {name}: {:.0} s, a chain of {} blocks",
            s.seconds, s.blocks
        );
    }
}

/// No output of the program, in any story, holds a word of a recovery
/// phrase or the password.
#[test]
fn no_output_contains_a_phrase_or_the_password() {
    let _ = (payments(), names(), multisig());
    let outputs = OUTPUTS.lock().unwrap();
    let mut tokens: Vec<String> = Vec::new();
    for file in PHRASE_FILES.lock().unwrap().iter() {
        let text = std::fs::read_to_string(file).expect("phrase file");
        for line in text.lines() {
            // `7. word-NN`: the token after the position.
            if let Some(token) = line.split_whitespace().nth(1) {
                tokens.push(token.to_string());
            }
        }
    }
    assert!(tokens.len() >= 24 * 3, "phrases were written to files");
    assert!(outputs.len() > 50, "the program was run many times");
    for out in outputs.iter() {
        assert!(!out.contains(PASSWORD), "an output contains the password");
        for token in &tokens {
            assert!(
                !out.contains(token.as_str()),
                "an output contains a word of a recovery phrase"
            );
        }
    }
}
