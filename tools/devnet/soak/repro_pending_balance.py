#!/usr/bin/env python3
"""Reproduces, on a private two-node devnet, what the soak test saw after a
reorganization: qubiqoin-walletd's getbalance counting the change of one of
its unconfirmed transactions that another of its unconfirmed transactions
spends.

  1. Nodes A and B; a miner on A pays a command-line wallet M.
  2. M pays 5 QBQ to the daemon's hot wallet (its only coin), confirmed on
     both nodes. B stops: this is the fork point.
  3. On A: the daemon sends S (1 QBQ), a block confirms it; the daemon sends
     T (1 QBQ), which can only spend S's change; a block confirms it.
  4. A stops; B mines alone until its chain has more work; A starts again
     with B as its peer and reorganizes: S and T are unconfirmed again, T
     spending S's output.
  5. getbalance, getbalances.mine.trusted and listunspent 0 are compared
     with what the wallet holds: 5 QBQ - S - T - both fees.

Runs inside the soak tools image with no network:

  docker run --rm --network none qbq-soak-tools:3 python3 /opt/qubiqoin/tools/devnet/soak/repro_pending_balance.py

Uses the exchange simulator's process helpers. TEST passwords only.
Prints one JSON object per step. Standard library only.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
for cand in [*(p / "exchange-sim" for p in HERE.parents[1:2]), Path("/opt/qubiqoin/tools/exchange-sim")]:
    if (cand / "exchange_sim.py").is_file():
        sys.path.insert(0, str(cand))
        break
import exchange_sim as es  # noqa: E402

HOT_PW = "TEST-repro-hot-not-a-secret-8"
M_PW = "TEST-repro-m-not-a-secret-9"


class Sim:
    def __init__(self):
        self.work = Path("/tmp/repro2")
        self.work.mkdir(parents=True, exist_ok=True)

    def exe(self, name: str) -> Path:
        return Path("/usr/local/bin") / name


def say(step: str, **kw) -> None:
    print(json.dumps({"step": step, **kw}, default=str), flush=True)


def cli(sim: Sim, wallet: str, pw: str, node: es.Node, *args, check=True):
    env = dict(os.environ, QUBIQOIN_WALLET_PASSWORD=pw)
    p = subprocess.run(["qubiqoin-wallet-cli", "--network", "devnet", "--json", "--wallet", str(sim.work / wallet),
                        "--node", node.url, *args], env=env, capture_output=True, text=True,
                       stdin=subprocess.DEVNULL, timeout=600)
    if check and p.returncode != 0:
        raise RuntimeError(f"{args[0]}: {p.stderr.strip()[:300]}")
    return json.loads(p.stdout) if p.stdout.strip() else {}


def main() -> int:
    sim = Sim()
    a = es.Node(sim, "a", 42680, 42681)
    b = es.Node(sim, "b", 42682, 42683)
    a.start([])
    b.start([42680])
    subprocess.run(["qubiqoin-wallet-cli", "--network", "devnet", "--json", "--wallet", str(sim.work / "m.qbq"),
                    "--offline", "new", "--phrase-out", str(sim.work / "m.phrase"), "--birthday", "0"],
                   env=dict(os.environ, QUBIQOIN_WALLET_PASSWORD=M_PW), check=True, capture_output=True)
    subprocess.run(["qubiqoin-wallet-cli", "--network", "devnet", "--json", "--wallet", str(sim.work / "hot.qbq"),
                    "--offline", "new", "--phrase-out", str(sim.work / "hot.phrase"), "--birthday", "0"],
                   env=dict(os.environ, QUBIQOIN_WALLET_PASSWORD=HOT_PW), check=True, capture_output=True)
    m_addr = cli(sim, "m.qbq", M_PW, a, "mining-address")["address"]
    miner_a = es.Miner(sim, "miner-a", a, [m_addr, cli(sim, "m.qbq", M_PW, a, "mining-address", "--rotate")["address"]], 1)
    miner_a.mine_to(30)

    # The daemon over the hot wallet, following node A.
    datadir = sim.work / "walletd"
    wd = es.Proc("walletd", ["qubiqoin-walletd", "--network", "devnet", "--datadir", str(datadir),
                             "--wallet", str(sim.work / "hot.qbq"), "--node", a.url, "--rpcport", "42685",
                             "--poll-interval-ms", "300", "--stdin-control"], sim.work / "walletd.log")
    while not es.port_open(42685):
        time.sleep(0.2)
    rpc = es.Walletd(42685, datadir)
    rpc.read_cookie()
    rpc.call("walletpassphrase", HOT_PW, 36000)

    def synced(node):
        for _ in range(600):
            h, tip = node.tip()
            w = rpc.call("getwalletinfo")
            last = w.get("lastprocessedblock") or {}
            if last.get("hash") == tip and w["scanning"] is False:
                return
            time.sleep(0.3)
        raise RuntimeError("walletd did not reach the tip")

    hot = rpc.call("getnewaddress")
    while True:
        coins = [es.qubit(o["amount"]) for o in cli(sim, "m.qbq", M_PW, a, "utxos")["outputs"] if o["spendable"]]
        if sum(coins) > 6 * es.COIN:
            break
        miner_a.mine(1)
    fund = cli(sim, "m.qbq", M_PW, a, "send", hot, "5.0", "--yes")["txid"]
    for _ in range(10):
        miner_a.mine(1)
        if (a.tx(fund) or {}).get("status") == "confirmed":
            break
    miner_a.mine(2)
    deadline = time.time() + 60
    while a.tip() != b.tip() and time.time() < deadline:
        time.sleep(0.3)
    synced(a)
    say("funded", balance=rpc.call("getbalance"), coins=len(rpc.call("listunspent", 0)), fork_tip=a.tip())

    # The fork point: B leaves.
    b.stop()
    s = rpc.call("sendtoaddress", cli(sim, "m.qbq", M_PW, a, "address")["address"], "1.0", "", "", False, "repro-s")
    miner_a.mine(1)
    synced(a)
    t = rpc.call("sendtoaddress", cli(sim, "m.qbq", M_PW, a, "address")["address"], "1.0", "", "", False, "repro-t")
    miner_a.mine(1)
    synced(a)
    st, tt = rpc.call("gettransaction", s), rpc.call("gettransaction", t)
    t_in = [(i["txid"], i["index"]) for i in a.tx(t)["inputs"]]
    fee_s, fee_t = -es.qubit(st["fee"]), -es.qubit(tt["fee"])
    expected = 5 * es.COIN - 2 * es.COIN - fee_s - fee_t
    say("on A: S and T confirmed", s=s, t=t, t_spends=t_in, t_spends_s_output=any(x[0] == s for x in t_in),
        fee_s=fee_s, fee_t=fee_t, getbalance=rpc.call("getbalance"), expected=es.qbq(expected))
    a_h, _ = a.tip()
    a_work = int(es.http_json(f"{a.url}/v1/header/{a_h}")["work"])
    miner_a.stop()

    # B alone, until its chain carries more work.
    a.stop()
    b.start([])
    miner_b = es.Miner(sim, "miner-b", b, [m_addr], 1)
    while True:
        h, _ = b.tip()
        if int(es.http_json(f"{b.url}/v1/header/{h}")["work"]) > a_work and h > a_h:
            break
        miner_b.mine(1)
    miner_b.stop()
    say("B is heavier", b_tip=b.tip(), a_height=a_h)

    # A again, with B as its peer: it reorganizes.
    a.start([42682])
    deadline = time.time() + 180
    while a.tip() != b.tip() and time.time() < deadline:
        time.sleep(0.5)
    synced(a)
    time.sleep(8)  # the daemon hands S and T to the node again and asks about them
    gb = es.qubit(rpc.call("getbalance"))
    trusted = es.qubit(rpc.call("getbalances")["mine"]["trusted"])
    unspent = rpc.call("listunspent", 0)
    st, tt = rpc.call("gettransaction", s), rpc.call("gettransaction", t)
    say("after the reorganization", a_tip=a.tip(), s_confirmations=st["confirmations"], s_broadcast=st.get("broadcast"),
        t_confirmations=tt["confirmations"], t_broadcast=tt.get("broadcast"),
        node_has_s=(a.tx(s) or {}).get("status"), node_has_t=(a.tx(t) or {}).get("status"),
        getbalance=es.qbq(gb), trusted=es.qbq(trusted), expected=es.qbq(expected),
        over_reported=es.qbq(gb - expected), t_amount_plus_fee=es.qbq(es.COIN + fee_t),
        listunspent0=[(u["txid"][:16], u["vout"], u["amount"], u["confirmations"]) for u in unspent])

    # A block confirms both again.
    miner_c = es.Miner(sim, "miner-c", a, [m_addr], 1)
    miner_c.mine(1)
    miner_c.stop()
    synced(a)
    say("after one more block", getbalance=rpc.call("getbalance"), expected=es.qbq(expected),
        s_confirmations=rpc.call("gettransaction", s)["confirmations"],
        t_confirmations=rpc.call("gettransaction", t)["confirmations"])
    wd.stop()
    a.stop()
    b.stop()
    return 0


if __name__ == "__main__":
    sys.exit(main())
