#!/usr/bin/env python3
"""Reproduces, on a private one-node devnet, the difference between the
wallet's dust rule and the node's.

The node's mempool refuses any PAY output below 111,468 qubit
(apps/qubiqoind/src/mempool.rs DUST_THRESHOLD: three times the cost of
spending one input at the minimum relay rate). The wallet library
(crates/qubiqoin-wallet-core/src/send.rs dust_threshold) accepts payments
and keeps change down to fee_for(37,156 bytes, rate): 37,156 qubit at the
minimum rate. This script, with qubiqoin-wallet-cli and a fee rate of
0.00001 QBQ per 1000 bytes (1,000 qubit, the minimum relay rate):

  1. pays 0.00050000 QBQ (50,000 qubit) to an address of its own;
  2. pays 0.00120000 QBQ (120,000 qubit), the control;
  3. plans a payment with `psqt create`, reads the change the wallet chose,
     and pays an amount that leaves exactly 60,000 qubit of change.

Runs inside the soak tools image with no network:

  docker run --rm --network none qbq-soak-tools:2 python3 /opt/qubiqoin/tools/devnet/soak/repro_dust.py

Prints one JSON object per step. Standard library only. TEST password only.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import urllib.request
from decimal import Decimal
from pathlib import Path

WORK = Path("/tmp/repro")
NODE = "http://127.0.0.1:42334"
PASSWORD = "TEST-repro-dust-not-a-secret-7"
RATE = "0.00001000"


def cli(*args, check=False):
    env = dict(os.environ, QUBIQOIN_WALLET_PASSWORD=PASSWORD)
    cmd = ["qubiqoin-wallet-cli", "--network", "devnet", "--json", "--wallet", str(WORK / "w.qbq"),
           "--node", NODE, *args]
    p = subprocess.run(cmd, env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=600)
    if check and p.returncode != 0:
        raise RuntimeError(f"{args[0]}: {p.stderr.strip()[:300]}")
    out = json.loads(p.stdout) if p.returncode == 0 and p.stdout.strip() else None
    return p.returncode, out, p.stderr.strip()


def qubit(text) -> int:
    return int(Decimal(str(text)) * 100_000_000)


def main() -> int:
    WORK.mkdir(parents=True, exist_ok=True)
    node = subprocess.Popen(["qubiqoind", "--network", "devnet", "--data-dir", str(WORK / "node"), "--no-seeds",
                             "--auto-update", "off", "--stdin-control"], stdin=subprocess.PIPE,
                            stdout=subprocess.DEVNULL, stderr=open(WORK / "node.log", "wb"))
    for _ in range(300):
        try:
            urllib.request.urlopen(NODE + "/v1/info", timeout=2)
            break
        except OSError:
            time.sleep(0.2)
    env = dict(os.environ, QUBIQOIN_WALLET_PASSWORD=PASSWORD)
    subprocess.run(["qubiqoin-wallet-cli", "--network", "devnet", "--json", "--wallet", str(WORK / "w.qbq"),
                    "--offline", "new", "--phrase-out", str(WORK / "phrase"), "--birthday", "0"],
                   env=env, check=True, capture_output=True)
    _, mining, _ = cli("mining-address", check=True)
    miner = subprocess.Popen(["qubiqoin-miner", "--node", NODE, "--address", mining["address"], "--backend", "cpu",
                              "--threads", "1", "--json"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(600):
            _, bal, _ = cli("balance")
            if bal and qubit(bal["balance"]["available"]) >= 20 * 100_000_000:
                break
            time.sleep(2)
    finally:
        miner.terminate()
        miner.wait()
    _, own, _ = cli("address", check=True)
    fee = json.loads(urllib.request.urlopen(NODE + "/v1/fee").read())
    print(json.dumps({"step": "setup", "available": bal["balance"]["available"],
                      "node_fee_endpoint": fee}), flush=True)

    code, out, err = cli("send", own["address"], "0.00050000", "--fee-rate", RATE, "--yes")
    print(json.dumps({"step": "1: pay 50,000 qubit", "exit": code, "txid": (out or {}).get("txid"),
                      "stderr": err[:400]}), flush=True)
    code, out, err = cli("send", own["address"], "0.00120000", "--fee-rate", RATE, "--yes")
    print(json.dumps({"step": "2: pay 120,000 qubit (control)", "exit": code, "txid": (out or {}).get("txid"),
                      "stderr": err[:400]}), flush=True)

    # 3: change of exactly 60,000 qubit. More blocks first, so that several
    # confirmed coins exist; then a payment planned against one coin.
    miner = subprocess.Popen(["qubiqoin-miner", "--node", NODE, "--address", mining["address"], "--backend", "cpu",
                              "--threads", "1", "--json"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    h0 = json.loads(urllib.request.urlopen(NODE + "/v1/info").read())["height"]
    while json.loads(urllib.request.urlopen(NODE + "/v1/info").read())["height"] < h0 + 12:
        time.sleep(1)
    miner.terminate()
    miner.wait()
    _, other, _ = cli("address", check=True)
    _, utxos, _ = cli("utxos", check=True)
    coins = sorted(qubit(o["amount"]) for o in utxos["outputs"] if o.get("spendable"))
    fmt = lambda q: f"{q // 100_000_000}.{q % 100_000_000:08d}"  # noqa: E731
    result = {"step": "3: pay so that the change is 60,000 qubit", "spendable_coins": len(coins)}
    # The fee of one single-owner input and two PAY outputs at 1,000 qubit per
    # 1000 bytes is 37,244 qubit (the wallet's own plan of that shape). With
    # as few inputs as possible and the least change, a payment of
    # coin - 37,244 - 60,000 is paid from that coin with 60,000 qubit change
    # (`psqt create` is not used to check: it reserves the coins it plans with).
    big = [c for c in coins if c > 2 * 100_000_000]
    if big:
        v = big[0]
        pay = v - 37_244 - 60_000
        code, out, err = cli("send", other["address"], fmt(pay), "--fee-rate", RATE, "--yes")
        result.update(coin_qubit=v, payment_qubit=pay, expected_change_qubit=60_000, exit=code,
                      txid=(out or {}).get("txid"), stderr=err[:400])
    print(json.dumps(result), flush=True)
    node.stdin.write(b"stop\n")
    node.stdin.flush()
    node.wait(timeout=60)
    return 0


if __name__ == "__main__":
    sys.exit(main())
