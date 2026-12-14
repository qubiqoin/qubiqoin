//! A disposable Bitcoin Core regtest. No access to existing wallets or peers.
use bitcoin::consensus::{deserialize, encode::serialize_hex};
use bitcoin::{Address, Network, Transaction};
use qubiqoin_swap::bitcoin;
use serde_json::Value;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub struct Regtest {
    child: Child,
    dir: tempfile::TempDir,
    port: u16,
}

fn command(name: &str) -> Command {
    let path = PathBuf::from(std::env::var_os("QBQ_REGTEST_BIN").expect("set QBQ_REGTEST_BIN"));
    let mut cmd = Command::new(path.join(format!("{}{}", name, std::env::consts::EXE_SUFFIX)));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.arg("-regtest");
    cmd
}

impl Regtest {
    /// For the desktop observer test. This always refers to the current
    /// disposable process, never a user's configured Bitcoin Core.
    #[allow(dead_code)]
    pub fn test_endpoint(&self) -> (u16, PathBuf) {
        (self.port, self.dir.path().join("regtest/.cookie"))
    }

    pub fn start(time: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let child = command("bitcoind")
            .arg(format!("-datadir={}", dir.path().display()))
            .arg(format!("-rpcport={port}"))
            .args([
                "-listen=0",
                "-connect=0",
                "-dnsseed=0",
                "-txindex=1",
                "-fallbackfee=0.00002",
                "-printtoconsole=0",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .expect("start isolated Bitcoin Core");
        let mut core = Self { child, dir, port };
        let started = std::time::Instant::now();
        while !core.dir.path().join("regtest/.cookie").is_file() {
            assert!(
                core.child.try_wait().unwrap().is_none(),
                "Bitcoin Core exited during startup"
            );
            assert!(
                started.elapsed().as_secs() < 20,
                "Bitcoin Core did not create an RPC cookie"
            );
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(core.json(&["getblockchaininfo"])["chain"], "regtest");
        core.run(&["setmocktime", &time.to_string()]);
        core.run(&["createwallet", "qbq-regtest"]);
        core.mine("101");
        assert!(
            core.json(&["getbalances"])["mine"]["trusted"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        core
    }

    fn cli(&self) -> Command {
        let mut cmd = command("bitcoin-cli");
        cmd.arg(format!("-datadir={}", self.dir.path().display()))
            .arg(format!("-rpcport={}", self.port))
            .args(["-rpcwait", "-rpcwaittimeout=15", "-rpcclienttimeout=15"]);
        cmd
    }

    fn run(&self, args: &[&str]) -> String {
        let r = self.cli().args(args).output().unwrap();
        assert!(
            r.status.success(),
            "bitcoin-cli {} failed: {}",
            args[0],
            String::from_utf8_lossy(&r.stderr)
        );
        String::from_utf8(r.stdout).unwrap().trim().to_owned()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.run(args)).unwrap()
    }

    fn mine(&self, n: &str) {
        let address = self.run(&["getnewaddress"]);
        self.run(&["generatetoaddress", n, &address]);
    }

    pub fn payout(&self) -> Address {
        let address = self.run(&["getnewaddress", "Exchange", "bech32"]);
        assert_eq!(self.json(&["getaddressinfo", &address])["ismine"], true);
        address
            .parse::<Address<_>>()
            .unwrap()
            .require_network(Network::Regtest)
            .unwrap()
    }

    pub fn fund(&self, dest: &str, sats: u64) -> Transaction {
        let amount = format!("{}.{:08}", sats / 100_000_000, sats % 100_000_000);
        let txid = self.run(&["sendtoaddress", dest, &amount]);
        self.mine("6");
        let data = self.json(&["getrawtransaction", &txid, "1"]);
        let tx: Transaction =
            deserialize(&hex::decode(data["hex"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(tx.compute_txid().to_string(), txid);
        assert_eq!(data["confirmations"], 6);
        tx
    }

    pub fn acceptance(&self, tx: &Transaction) -> Value {
        let txs = serde_json::json!([serialize_hex(tx)]).to_string();
        self.json(&["testmempoolaccept", &txs])[0].clone()
    }

    pub fn exercise(&self, claim: &Transaction, refund: &Transaction, cancel: bool) -> Transaction {
        let point = claim.input[0].previous_output;
        let before = self.json(&[
            "gettxout",
            &point.txid.to_string(),
            &point.vout.to_string(),
            "true",
        ]);
        assert_eq!(before["confirmations"], 6);
        assert_eq!(self.acceptance(claim)["allowed"], true);
        assert_eq!(self.acceptance(refund)["allowed"], false);
        let tx = if cancel {
            let lock = u64::from(refund.lock_time.to_consensus_u32());
            self.run(&["setmocktime", &(lock + 60).to_string()]);
            self.mine("11");
            assert!(
                self.json(&["getblockchaininfo"])["mediantime"]
                    .as_u64()
                    .unwrap()
                    > lock
            );
            assert_eq!(self.acceptance(refund)["allowed"], true);
            refund
        } else {
            claim
        };
        self.submit_and_mine(tx)
    }

    pub fn submit_and_mine(&self, tx: &Transaction) -> Transaction {
        let id = self.run(&["sendrawtransaction", &serialize_hex(tx)]);
        self.mine("6");
        let data = self.json(&["getrawtransaction", &id, "1"]);
        assert_eq!(data["confirmations"], 6);
        let mined: Transaction =
            deserialize(&hex::decode(data["hex"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(&mined, tx);
        assert_eq!(mined.compute_wtxid().to_string(), data["hash"]);
        assert_eq!(
            self.json(&["gettxout", &id, "0", "true"])["confirmations"],
            6
        );
        mined
    }
}

impl Drop for Regtest {
    fn drop(&mut self) {
        if !self
            .cli()
            .arg("stop")
            .output()
            .is_ok_and(|r| r.status.success())
        {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}
