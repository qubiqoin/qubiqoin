#!/usr/bin/env python3
"""An exchange backend in miniature, against a real QUBIQOIN devnet.

The script behaves like the back office of an exchange and uses only what
`docs/integration/exchanges.md` and `docs/integration/walletd.md` document:
the wallet daemon's JSON-RPC for everything the exchange does, and the
node's public REST API for the independent recomputation at the end.

It starts everything itself, on loopback only (ports 42680 to 42685, 42790
and 42791, or eight from `--port-base` on):

  * two `qubiqoind` nodes (`--network devnet --no-seeds --allow-private-peers`);
  * the real `qubiqoin-miner`;
  * `qubiqoin-walletd` over a hot wallet, with cookie authentication;
  * a customer: the command-line wallet with a wallet file of its own.

What it checks (one PASS or FAIL line each; exit status 1 on any FAIL):

  * wrong and missing credentials are refused; a locked wallet refuses to
    send;
  * deposit addresses from `getnewaddress`; deposits found by polling
    `listsinceblock`, credited after a configurable number of
    confirmations; after every step the exchange's own ledger equals
    `getbalance`;
  * withdrawals with `sendtoaddress` and `sendmany` (with 1, 2 and 5
    inputs, timed), seen to confirm;
  * a withdrawal to a Q-ID name goes to the address the name resolves to; a
    name that is not registered, and later a name in its grace period, is
    refused;
  * a reorganization: the two nodes are separated, deposits are made and
    credited on one branch, a longer branch without them is mined on the
    other node (on which one of the deposits is double-spent), the nodes are
    joined again; the exchange must see both deposits in `removed`, reverse
    both credits, credit again the one that is mined again, and leave the
    double-spent one reversed;
  * a broadcast whose answer is lost: a proxy between the daemon and its
    node passes a withdrawal on to the node and loses the answer; the
    daemon must answer with the transaction id (not with an error), the
    exchange's retry with the same request id must return the same
    transaction, and the customer must be paid exactly once;
  * a client that times out while a withdrawal is being signed and closes
    its connection: its retry with the same request id is told that the
    send is being worked on, then gets the transaction id, and the customer
    is paid exactly once;
  * more deposit addresses than one key pool, and at the end a second
    daemon over a wallet file restored from the recovery phrase on an empty
    data directory: it must find every deposit and agree with the ledger;
  * at the end: the exchange's ledger, the daemon's balances and a
    recomputation from the node's block data agree.

    cargo build --release -p qubiqoind -p qubiqoin-miner -p qubiqoin-walletd -p qubiqoin-wallet-cli
    python tools/exchange-sim/exchange_sim.py

Standard library only. Every wallet is made by the programs under test with
an obviously fake TEST password; no recovery phrase and no password is
printed or logged. Every process is stopped at the end and the ports are
checked.
"""

from __future__ import annotations

import argparse
import base64
import http.client
import http.server
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from decimal import Decimal
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
COIN = 100_000_000
# TEST passwords: not secrets. They are never printed.
HOT_PASSWORD = "TEST-exchange-hot-wallet-not-a-secret-5"
CUSTOMER_PASSWORD = "TEST-customer-wallet-not-a-secret-6"

N1_P2P, N1_API = 42680, 42681
N2_P2P, N2_API = 42682, 42683
RPC_PORT = 42685
# The proxy between the daemon and node 1, and the restored daemon.
PROXY_PORT = 42790
RPC2_PORT = 42791
ALL_PORTS = [N1_P2P, N1_API, N2_P2P, N2_API, RPC_PORT, PROXY_PORT, RPC2_PORT]
# What the daemons run with: 20 addresses kept ready, and 12 addresses
# watched beyond the highest one that was ever paid.
KEYPOOL, LOOKAHEAD = "20", "12"


def qubit(amount) -> int:
    """A JSON-RPC amount (decimal QBQ) as an exact integer of qubit."""
    q = Decimal(str(amount)) * COIN
    assert q == q.to_integral_value(), f"{amount} has more than 8 digits"
    return int(q)


def qbq(q: int) -> str:
    """Qubit as decimal QBQ with exactly eight fractional digits."""
    sign = "-" if q < 0 else ""
    q = abs(q)
    return f"{sign}{q // COIN}.{q % COIN:08d}"


class Checks:
    def __init__(self):
        self.results: list[tuple[str, bool, str]] = []

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.results.append((name, bool(ok), detail))
        line = f"[{'PASS' if ok else 'FAIL'}] {name}"
        print(line + (f": {detail}" if detail else ""), flush=True)
        return bool(ok)

    @property
    def failed(self):
        return [r for r in self.results if not r[1]]


def port_open(port: int) -> bool:
    with socket.socket() as s:
        s.settimeout(0.3)
        return s.connect_ex(("127.0.0.1", port)) == 0


class Proc:
    """A child process that stops on the line `stop` on its standard input."""

    def __init__(self, name: str, args: list[str], log: Path, env: dict | None = None):
        self.name = name
        self.log_path = log
        self.log = open(log, "ab")
        self.p = subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=self.log,
            stderr=subprocess.STDOUT,
            env=env,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )

    def line(self, text: str) -> None:
        try:
            self.p.stdin.write((text + "\n").encode())
            self.p.stdin.flush()
        except OSError:
            pass

    def running(self) -> bool:
        return self.p.poll() is None

    def stop(self, timeout: float = 30.0):
        if self.running():
            self.line("stop")
            try:
                self.p.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                self.p.kill()
                self.p.wait()
                self.log.close()
                return None
        if not self.log.closed:
            self.log.close()
        return self.p.returncode


def http_json(url: str, timeout: float = 10.0):
    with urllib.request.urlopen(url, timeout=timeout) as r:
        return json.loads(r.read().decode())


class Node:
    """One `qubiqoind` on loopback, read through its public REST API."""

    def __init__(self, sim: "Sim", name: str, p2p: int, api: int):
        self.sim, self.name, self.p2p, self.api = sim, name, p2p, api
        self.url = f"http://127.0.0.1:{api}"
        self.proc: Proc | None = None

    def start(self, peers: list[int]) -> None:
        data = self.sim.work / self.name
        data.mkdir(parents=True, exist_ok=True)
        args = [
            str(self.sim.exe("qubiqoind")), "--network", "devnet", "--data-dir", str(data),
            "--listen", f"127.0.0.1:{self.p2p}", "--rpc", f"127.0.0.1:{self.api}",
            "--no-seeds", "--allow-private-peers", "--stdin-control", "--log-level", "warn",
        ]
        for p in peers:
            args += ["--peer", f"127.0.0.1:{p}"]
        self.proc = Proc(self.name, args, self.sim.work / f"{self.name}.log")
        deadline = time.time() + 60
        while time.time() < deadline:
            try:
                self.info()
                return
            except (urllib.error.URLError, OSError, ValueError):
                if not self.proc.running():
                    break
                time.sleep(0.2)
        raise RuntimeError(f"{self.name} did not answer on its API")

    def stop(self):
        code = self.proc.stop() if self.proc else 0
        self.proc = None
        return code

    def info(self):
        return http_json(self.url + "/v1/info")

    def height(self) -> int:
        return self.info()["height"]

    def tip(self) -> tuple[int, str]:
        i = self.info()
        return i["height"], i["tip"]

    def tx(self, txid: str):
        try:
            return http_json(f"{self.url}/v1/tx/{txid}")
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise

    def block(self, height: int):
        return http_json(f"{self.url}/v1/block/{height}")

    def wait_height(self, height: int, timeout: float) -> bool:
        deadline = time.time() + timeout
        while time.time() < deadline:
            if self.height() >= height:
                return True
            time.sleep(0.1)
        return False


class Miner:
    """The real miner as two processes that pay two addresses, used in turn.

    The node reuses a block template for the same tip and payout address
    for ten seconds even when the mempool changed. The process that did not
    mine the last block has no template for the tip and gets a fresh one, so
    a transaction that was just sent is in the next block.
    """

    def __init__(self, sim: "Sim", name: str, node: Node, addresses: list[str], threads: int):
        self.node = node
        self.turn = 0
        self.procs = []
        for i, address in enumerate(addresses):
            p = Proc(
                f"{name}-{i}",
                [str(sim.exe("qubiqoin-miner")), "--node", node.url, "--address", address,
                 "--backend", "cpu", "--threads", str(threads), "--json", "--stdin-control"],
                sim.work / f"{name}-{i}.log",
            )
            p.line("pause")
            self.procs.append(p)

    def mine_to(self, height: int, timeout: float = 1800.0) -> int:
        if self.node.height() < height:
            p = self.procs[self.turn % len(self.procs)]
            self.turn += 1
            p.line("resume")
            ok = self.node.wait_height(height, timeout)
            p.line("pause")
            if not ok:
                raise RuntimeError(f"the miner did not reach height {height}")
            time.sleep(0.4)  # a block that was being submitted lands
        return self.node.height()

    def mine(self, blocks: int = 1) -> int:
        return self.mine_to(self.node.height() + blocks)

    def stop(self):
        return [p.stop() for p in self.procs]


class LossyProxy:
    """A proxy between the wallet daemon and its node that can lose the
    answer to a submission.

    In the mode `lose` a `POST /v1/tx` is passed on to the node and the
    daemon is told `503`; a `GET /v1/tx/<txid>` is answered `503` without
    asking the node. So the node has the transaction, and the daemon can
    neither see the answer nor ask.
    """

    BUSY = b'{"error":{"code":"busy","message":"try again"}}'

    def __init__(self, port: int, upstream: int):
        self.mode = "pass"
        self.accepted = 0  # submissions the node took
        proxy = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *args):  # no access log
                pass

            def answer(self, status: int, data: bytes, ctype: str = "application/json"):
                try:
                    self.send_response(status)
                    self.send_header("Content-Type", ctype)
                    self.send_header("Content-Length", str(len(data)))
                    self.send_header("Connection", "close")
                    self.end_headers()
                    self.wfile.write(data)
                except OSError:
                    pass

            def relay(self):
                length = int(self.headers.get("Content-Length") or 0)
                body = self.rfile.read(length) if length else None
                submit = self.command == "POST" and self.path.startswith("/v1/tx")
                lookup = self.command == "GET" and self.path.startswith("/v1/tx/")
                if proxy.mode == "lose" and lookup:
                    return self.answer(503, proxy.BUSY)
                try:
                    conn = http.client.HTTPConnection("127.0.0.1", upstream, timeout=60)
                    headers = {"Connection": "close"}
                    if self.headers.get("Content-Type"):
                        headers["Content-Type"] = self.headers["Content-Type"]
                    conn.request(self.command, self.path, body=body, headers=headers)
                    r = conn.getresponse()
                    data, status = r.read(), r.status
                    ctype = r.getheader("Content-Type") or "application/json"
                    conn.close()
                except (OSError, http.client.HTTPException):
                    return self.answer(502, b"{}")
                if submit and status == 200:
                    proxy.accepted += 1
                if proxy.mode == "lose" and submit:
                    return self.answer(503, proxy.BUSY)
                self.answer(status, data, ctype)

            do_GET = relay
            do_POST = relay

        class Server(http.server.ThreadingHTTPServer):
            daemon_threads = True

            def handle_error(self, request, client_address):  # a closed connection
                pass

        self.server = Server(("127.0.0.1", port), Handler)
        self.url = f"http://127.0.0.1:{port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def stop(self) -> None:
        self.server.shutdown()
        self.server.server_close()


class RpcError(Exception):
    def __init__(self, code: int, message: str, status: int):
        super().__init__(f"{code}: {message}")
        self.code, self.message, self.status = code, message, status


class Walletd:
    """JSON-RPC client of the wallet daemon, with cookie authentication."""

    def __init__(self, port: int, datadir: Path):
        self.url = f"http://127.0.0.1:{port}/"
        self.datadir = datadir
        self.auth = None

    def read_cookie(self) -> None:
        cookie = (self.datadir / ".cookie").read_text()
        self.auth = "Basic " + base64.b64encode(cookie.encode()).decode()

    def raw(self, method: str, params: list, auth: str | None, timeout: float = 600.0):
        body = json.dumps({"jsonrpc": "1.0", "id": "sim", "method": method, "params": params})
        req = urllib.request.Request(self.url, data=body.encode(),
                                     headers={"Content-Type": "application/json"})
        if auth:
            req.add_header("Authorization", auth)
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                # Amounts are decimals: never let them pass through a float.
                return r.status, json.loads(r.read().decode(), parse_float=Decimal)
        except urllib.error.HTTPError as e:
            text = e.read().decode()
            try:
                return e.code, json.loads(text, parse_float=Decimal)
            except ValueError:
                return e.code, None

    def call(self, method: str, *params, timeout: float = 600.0):
        status, body = self.raw(method, list(params), self.auth, timeout)
        if body is None:
            raise RpcError(0, f"HTTP {status}", status)
        if body.get("error"):
            raise RpcError(body["error"]["code"], body["error"]["message"], status)
        return body["result"]

    def call_and_give_up(self, method: str, params: list, seconds: float) -> bool:
        """Sends a call like an HTTP client with a short timeout: if no
        answer arrives within `seconds`, the connection is closed. Returns
        whether the client gave up."""
        body = json.dumps({"jsonrpc": "1.0", "id": "sim", "method": method, "params": params})
        host, port = self.url.split("//")[1].rstrip("/").split(":")
        conn = http.client.HTTPConnection(host, int(port), timeout=seconds)
        try:
            conn.request("POST", "/", body=body.encode(),
                         headers={"Content-Type": "application/json", "Authorization": self.auth})
            conn.getresponse().read()
            return False
        except (TimeoutError, socket.timeout):
            return True
        finally:
            conn.close()


class Customer:
    """The command-line wallet with its own wallet file."""

    def __init__(self, sim: "Sim", wallet: Path, node: Node):
        self.sim, self.wallet, self.node = sim, wallet, node

    def run(self, *args, node: Node | None = None, check: bool = True):
        env = dict(os.environ)
        env["QUBIQOIN_WALLET_PASSWORD"] = CUSTOMER_PASSWORD
        cmd = [str(self.sim.exe("qubiqoin-wallet-cli")), "--network", "devnet", "--json",
               "--wallet", str(self.wallet), "--node", (node or self.node).url, *args]
        p = subprocess.run(cmd, env=env, stdin=subprocess.DEVNULL, capture_output=True,
                           text=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if p.returncode != 0:
            if check:
                raise RuntimeError(f"customer wallet: {args[0]} failed: {p.stderr.strip()[:400]}")
            return None
        return json.loads(p.stdout) if p.stdout.strip() else {}

    def available(self) -> int:
        return qubit(self.run("balance")["balance"]["available"])

    def spendable_coins(self) -> list[int]:
        outs = self.run("utxos")["outputs"]
        return sorted((qubit(o["amount"]) for o in outs if o["spendable"]), reverse=True)


class Exchange:
    """The exchange's own books: users, deposits, withdrawals."""

    def __init__(self, rpc: Walletd, checks: Checks, confirmations: int):
        self.rpc, self.checks, self.conf = rpc, checks, confirmations
        self.address_user: dict[str, str] = {}
        self.balance: dict[str, int] = {}        # user -> credited qubit
        self.deposits: dict[tuple[str, int], dict] = {}  # (txid, vout) -> record
        self.cursor = ""                          # lastblock of the last poll
        self.withdrawn = 0                        # amounts sent out
        self.fees = 0                             # network fees paid
        self.withdrawals: list[dict] = []
        self.events: list[str] = []

    def new_user(self, user: str) -> str:
        address = self.rpc.call("getnewaddress", user)
        self.address_user[address] = user
        self.balance[user] = 0
        return address

    def poll(self) -> dict:
        """One round of deposit detection with `listsinceblock`."""
        r = self.rpc.call("listsinceblock", self.cursor, self.conf)
        # 1. What a reorganization took away.
        for t in r.get("removed", []):
            key = (t["txid"], t["vout"])
            d = self.deposits.get(key)
            if d is None or t["category"] != "receive":
                continue
            if d["state"] == "credited":
                self.balance[d["user"]] -= d["amount"]
                self.events.append(f"reversed {t['txid'][:12]} for {d['user']}")
            d["state"] = "removed"
            d["confirmations"] = 0
        # 2. What is in the chain now.
        for t in r["transactions"]:
            if t["category"] != "receive" or t["address"] not in self.address_user:
                continue
            key = (t["txid"], t["vout"])
            d = self.deposits.setdefault(key, {
                "user": self.address_user[t["address"]],
                "amount": qubit(t["amount"]),
                "state": "seen",
                "confirmations": 0,
            })
            d["confirmations"] = t["confirmations"]
            if d["state"] == "removed" and t["confirmations"] >= 1:
                d["state"] = "seen"
            if d["state"] == "seen" and t["confirmations"] >= self.conf:
                d["state"] = "credited"
                self.balance[d["user"]] += d["amount"]
                self.events.append(f"credited {t['txid'][:12]} to {d['user']}")
        self.cursor = r["lastblock"]
        return r

    def credited_total(self) -> int:
        return sum(self.balance.values())

    def in_chain_not_credited(self) -> int:
        return sum(d["amount"] for d in self.deposits.values()
                   if d["state"] == "seen" and d["confirmations"] >= 1)

    def expected_wallet_balance(self) -> int:
        """What the hot wallet must hold according to the exchange's books:
        every deposit that is in the chain, less everything sent out and the
        network fees. (Users' balances fall by the amount of a withdrawal;
        the fee is the exchange's cost.)"""
        deposits_in_chain = sum(d["amount"] for d in self.deposits.values()
                                if d["state"] in ("seen", "credited") and d["confirmations"] >= 1)
        return deposits_in_chain - self.withdrawn - self.fees

    def ledger_equals_wallet(self, step: str) -> bool:
        wallet = qubit(self.rpc.call("getbalance"))
        mine = self.expected_wallet_balance()
        return self.checks.check(f"ledger equals getbalance {step}", wallet == mine,
                                 f"ledger {qbq(mine)}, getbalance {qbq(wallet)}")

    def record_withdrawal(self, user_amounts: dict[str, int], txid: str, seconds: float,
                          outputs: int = 1) -> dict:
        """Books a withdrawal that paid `outputs` recipients: the users'
        balances fall by the amounts, the network fee is the exchange's."""
        tx = self.rpc.call("gettransaction", txid)
        fee = -qubit(tx["fee"])
        for user, amount in user_amounts.items():
            self.balance[user] -= amount
        self.withdrawn += sum(user_amounts.values())
        self.fees += fee
        w = {"txid": txid, "fee": fee, "inputs": tx["inputs"], "seconds": seconds,
             "amount": sum(user_amounts.values()), "outputs": outputs}
        self.withdrawals.append(w)
        return w

    def credits_follow_confirmations(self) -> bool:
        """A deposit is credited exactly when it has the required number of
        confirmations."""
        return all((d["state"] == "credited") == (d["confirmations"] >= self.conf)
                   for d in self.deposits.values() if d["state"] != "removed")


class Sim:
    def __init__(self, args):
        self.args = args
        self.bin = (REPO / args.bin).resolve()
        self.work = Path(args.work) if args.work else Path(tempfile.gettempdir()) / "qubiqoin-exchange-sim"
        if self.work.exists():
            shutil.rmtree(self.work)
        self.work.mkdir(parents=True)
        self.checks = Checks()
        self.n1 = Node(self, "node1", N1_P2P, N1_API)
        self.n2 = Node(self, "node2", N2_P2P, N2_API)
        self.miner: Miner | None = None
        self.walletd_proc: Proc | None = None
        self.restored_proc: Proc | None = None
        self.proxy: LossyProxy | None = None
        self.far_deposit = ""
        self.timings: list[str] = []
        self.started = time.time()

    def exe(self, name: str) -> Path:
        p = self.bin / (name + (".exe" if os.name == "nt" else ""))
        if not p.is_file():
            raise RuntimeError(f"{p} is missing: build the release binaries first")
        return p

    # ---- helpers ---------------------------------------------------------

    def wait_agree(self, timeout: float = 120.0) -> bool:
        deadline = time.time() + timeout
        while time.time() < deadline:
            if self.n1.tip() == self.n2.tip():
                return True
            time.sleep(0.2)
        return False

    def wait_walletd(self, rpc: Walletd, node: Node, timeout: float = 300.0) -> None:
        """Waits until the daemon has scanned up to the node's tip."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            height, tip = node.tip()
            info = rpc.call("getwalletinfo")
            last = info.get("lastprocessedblock") or {}
            if (last.get("hash") == tip and last.get("height") == height and info["scanning"] is False
                    and info["first_scan"]["active"] is False):
                return
            time.sleep(0.2)
        raise RuntimeError("the wallet daemon did not reach the node's tip")

    def confirm(self, node: Node, txids: list[str], miner: Miner | None = None, limit: int = 10) -> None:
        """Mines until the node has every transaction in a block."""
        miner = miner or self.miner
        for _ in range(limit):
            miner.mine(1)
            if all((node.tx(t) or {}).get("status") == "confirmed" for t in txids):
                return
        raise RuntimeError("transactions were not confirmed: " + ", ".join(t[:12] for t in txids))

    def fund_customer(self, customer: Customer, need: int, coins: int = 1, each: int = 0) -> None:
        """Mines until the customer can spend `need` qubit, with at least
        `coins` separate coins of at least `each` qubit."""
        while True:
            have = customer.spendable_coins()
            if sum(have) >= need and len([v for v in have if v >= each]) >= coins:
                return
            if self.n1.height() > 140:
                raise RuntimeError("the customer did not earn enough")
            self.miner.mine(1)

    def step(self, rpc: Walletd, ex: Exchange, name: str) -> None:
        self.wait_walletd(rpc, self.n1)
        ex.poll()
        ex.ledger_equals_wallet(name)

    # ---- the run ---------------------------------------------------------

    def run(self) -> None:
        c = self.checks
        conf = self.args.confirmations
        self.n1.start([])
        self.n2.start([N1_P2P])
        c.check("two nodes answer on devnet",
                self.n1.info()["network"] == "devnet" and self.n1.info()["genesis"] == self.n2.info()["genesis"])

        # The customer: a wallet made by the command-line wallet.
        customer = Customer(self, self.work / "customer.qbq", self.n1)
        customer.run("new", "--phrase-out", str(self.work / "customer.phrase"), "--gap-limit", "5")
        pay_a = customer.run("mining-address")["address"]
        pay_b = customer.run("mining-address", "--rotate")["address"]
        self.miner = Miner(self, "miner", self.n1, [pay_a, pay_b], self.args.threads)
        self.miner.mine_to(8)

        # The exchange's hot wallet, made the same way, and the daemon over it.
        hot_file = self.work / "hot.qbq"
        env = dict(os.environ)
        env["QUBIQOIN_WALLET_PASSWORD"] = HOT_PASSWORD
        made = subprocess.run(
            [str(self.exe("qubiqoin-wallet-cli")), "--network", "devnet", "--json", "--wallet", str(hot_file),
             "--node", self.n1.url, "new", "--phrase-out", str(self.work / "hot.phrase"), "--birthday", "0"],
            env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if made.returncode != 0:
            raise RuntimeError("the hot wallet could not be made: " + made.stderr.strip()[:300])
        hot_first_address = json.loads(made.stdout).get("address")
        datadir = self.work / "walletd"
        # The daemon reaches its node through a proxy that can lose answers.
        self.proxy = LossyProxy(PROXY_PORT, N1_API)
        self.walletd_proc = Proc("walletd", [
            str(self.exe("qubiqoin-walletd")), "--network", "devnet", "--datadir", str(datadir),
            "--wallet", str(hot_file), "--node", self.proxy.url, "--rpcport", str(RPC_PORT),
            "--poll-interval-ms", "300", "--keypool", KEYPOOL, "--lookahead", LOOKAHEAD,
            "--stdin-control"],
            self.work / "walletd.log")
        deadline = time.time() + 60
        while not port_open(RPC_PORT):
            if time.time() > deadline or not self.walletd_proc.running():
                raise RuntimeError("the wallet daemon did not start")
            time.sleep(0.1)
        rpc = Walletd(RPC_PORT, datadir)
        rpc.read_cookie()

        # ---- credentials and the lock ----
        status, _ = rpc.raw("getbalance", [], None)
        c.check("a request without credentials is refused", status == 401, f"HTTP {status}")
        wrong = "Basic " + base64.b64encode(b"__cookie__:" + b"0" * 64).decode()
        status, _ = rpc.raw("getbalance", [], wrong)
        c.check("a request with wrong credentials is refused", status == 401, f"HTTP {status}")
        status, body = rpc.raw("getbalance", [], rpc.auth)
        c.check("the cookie of the data directory is accepted",
                status == 200 and body["error"] is None, f"HTTP {status}")
        try:
            rpc.call("sendtoaddress", pay_a, "0.1")
            c.check("a wallet that was never unlocked refuses to send", False, "it sent")
        except RpcError as e:
            c.check("a wallet that was never unlocked refuses to send", e.code == -13, str(e))
        try:
            rpc.call("walletpassphrase", "TEST-wrong-passphrase", 60)
            c.check("a wrong passphrase is refused", False, "accepted")
        except RpcError as e:
            c.check("a wrong passphrase is refused", e.code == -14, str(e))
        rpc.call("walletpassphrase", HOT_PASSWORD, 36000)
        self.wait_walletd(rpc, self.n1)
        info = rpc.call("getwalletinfo")
        c.check("after walletpassphrase the wallet is unlocked and has a key pool",
                info["unlocked_until"] > time.time() and info["keypoolsize"] >= 5,
                f"keypoolsize {info['keypoolsize']}")

        ex = Exchange(rpc, c, conf)
        users = [f"user{i}" for i in range(1, self.args.users + 1)]
        address = {u: ex.new_user(u) for u in users}
        c.check(f"{len(users)} deposit addresses from getnewaddress",
                len(set(address.values())) == len(users) and all(a.startswith("dqbq1") for a in address.values()))
        c.check("the address the wallet's creation showed is not handed out to a customer",
                bool(hot_first_address) and hot_first_address not in address.values(),
                "the daemon skipped it")
        ex.poll()
        ex.ledger_equals_wallet("before any deposit")

        # ---- a Q-ID name of the customer, registered early ----
        name = "simshop"
        try:
            rpc.call("sendtoaddress", f"{name}.q", "0.1")
            c.check("a withdrawal to a name that is not registered is refused", False, "it sent")
        except RpcError as e:
            c.check("a withdrawal to a name that is not registered is refused", e.code == -5, str(e))
        self.fund_customer(customer, 2 * COIN)
        commit = customer.run("name", "commit", name, "--yes")
        self.confirm(self.n1, [commit["txid"]])

        # ---- deposits: two separate transactions, then one to many ----
        self.fund_customer(customer, 4 * COIN, coins=2, each=110_000_000)
        d1 = customer.run("send", address["user1"], "1.0", "--yes")["txid"]
        d2 = customer.run("send", address["user2"], "0.5", "--yes")["txid"]
        self.confirm(self.n1, [d1, d2])
        self.step(rpc, ex, "after two deposits in a block")
        c.check("both deposits are detected; each is credited only once it has the required confirmations",
                len(ex.deposits) == 2 and ex.credits_follow_confirmations()
                and ex.credited_total() + ex.in_chain_not_credited() == 150_000_000,
                f"credited {qbq(ex.credited_total())}, waiting {qbq(ex.in_chain_not_credited())}, "
                f"confirmations {[d['confirmations'] for d in ex.deposits.values()]}")

        # The name: its pre-commitment is old enough by now.
        commits = customer.run("name", "list")["open_commitments"]
        self.miner.mine_to(commits[0]["register_from"] - 1)
        registered = customer.run("name", "register", name, "--yes")
        shop_address = customer.run("address", "--label", "shop")["address"]

        many = [f"{address['user3']}=0.4", f"{address['user4']}=0.3"] + [f"{address['user5']}=0.2"] * 5
        self.fund_customer(customer, 2 * COIN)
        d3 = customer.run("send-many", *many, "--yes")["txid"]
        self.confirm(self.n1, [registered["txid"], d3])
        self.miner.mine(conf)
        self.step(rpc, ex, f"after every deposit has {conf} confirmations")
        c.check("each deposit of the two single transactions is credited once",
                ex.balance["user1"] == COIN and ex.balance["user2"] == COIN // 2,
                f"user1 {qbq(ex.balance['user1'])}, user2 {qbq(ex.balance['user2'])}")
        c.check("one transaction with seven outputs is seven deposits",
                ex.balance["user3"] == 40_000_000 and ex.balance["user4"] == 30_000_000
                and ex.balance["user5"] == COIN and len(ex.deposits) == 9,
                f"{len(ex.deposits)} deposits, user5 {qbq(ex.balance['user5'])}")
        ex.poll()
        c.check("polling again credits nothing twice", ex.credited_total() == 320_000_000,
                qbq(ex.credited_total()))

        # ---- the name resolves: point it at the shop address ----
        updated = customer.run("name", "update", name, "--target", shop_address, "--yes")
        self.confirm(self.n1, [updated["txid"]])
        self.wait_walletd(rpc, self.n1)

        # ---- withdrawals: 1 input, 2 inputs (sendmany), 5 inputs ----
        # The hot wallet holds coins of 1.0, 0.5, 0.4, 0.3 and five of 0.2.
        # It spends as few coins as possible and, among those choices, the
        # one with the least change: 0.3 takes the coin of 0.4; 1.2 then
        # needs two coins (1.0 and 0.3); the next 1.2 needs the 0.5 and
        # four of the 0.2.
        customer_address = customer.run("address", "--label", "withdrawals")["address"]
        other = customer.run("address")["address"]
        t = time.time()
        txid = rpc.call("sendtoaddress", customer_address, "0.3", "user1 withdrawal")
        w1 = ex.record_withdrawal({"user1": 30_000_000}, txid, time.time() - t)
        t = time.time()
        txid = rpc.call("sendmany", "", {customer_address: "0.7", other: "0.5"})
        w2 = ex.record_withdrawal({"user1": 70_000_000, "user2": 50_000_000}, txid, time.time() - t,
                                  outputs=2)
        t = time.time()
        txid = rpc.call("sendtoaddress", customer_address, "1.2")
        w3 = ex.record_withdrawal({"user5": COIN, "user3": 20_000_000}, txid, time.time() - t)
        for w in (w1, w2, w3):
            self.timings.append(f"a send with {w['inputs']} input(s) took {w['seconds']:.2f} s "
                                f"(fee {qbq(w['fee'])} QBQ)")
        c.check("withdrawals used 1, 2 and 5 inputs", [w["inputs"] for w in (w1, w2, w3)] == [1, 2, 5],
                str([w["inputs"] for w in (w1, w2, w3)]))
        ex.ledger_equals_wallet("right after three withdrawals (unconfirmed)")
        self.confirm(self.n1, [w["txid"] for w in (w1, w2, w3)])
        self.miner.mine(conf)
        self.step(rpc, ex, "after the withdrawals confirmed")
        confs = [rpc.call("gettransaction", w["txid"])["confirmations"] for w in (w1, w2, w3)]
        c.check("the exchange sees its withdrawals confirm", all(x >= conf for x in confs), str(confs))
        got = customer.run("history", "--limit", "200")["transactions"]
        c.check("the customer received the three withdrawals",
                all(any(x["txid"] == w["txid"] and x.get("status") == "confirmed" for x in got)
                    for w in (w1, w2, w3)))

        # ---- a withdrawal to a Q-ID name ----
        t = time.time()
        r = rpc.call("sendtoaddress", f"{name}.q", "0.2")
        c.check("a withdrawal to a name returns the address the name resolves to",
                isinstance(r, dict) and r["address"] == shop_address and r["name"] == f"{name}.q",
                json.dumps(r, default=str))
        w4 = ex.record_withdrawal({"user3": 20_000_000}, r["txid"], time.time() - t)
        self.confirm(self.n1, [w4["txid"]])
        paid = self.n1.tx(w4["txid"])
        c.check("the node shows that payment going to the name's target address",
                any(o["address"] == shop_address and o["value"] == 20_000_000 for o in paid["outputs"]))
        self.step(rpc, ex, "after the withdrawal to a name")

        # ---- a broadcast whose answer is lost ----
        lost_to = customer.run("address", "--label", "lost-answer")["address"]
        request = [lost_to, "0.1", "user4 withdrawal", "", False, "sim-w1"]
        accepted = self.proxy.accepted
        self.proxy.mode = "lose"
        t = time.time()
        try:
            first = rpc.call("sendtoaddress", *request)
        except RpcError as e:
            first = f"error {e}"
        seconds = time.time() - t
        c.check("a send whose answer from the node is lost returns the transaction id, not an error",
                len(first) == 64 and self.proxy.accepted == accepted + 1,
                f"{first[:80]}; the node took {self.proxy.accepted - accepted} submission(s)")
        shown = rpc.call("gettransaction", first)
        c.check("the daemon says that no node confirmed taking it, and keeps it with its coins reserved",
                shown.get("broadcast") == "unknown" and shown["confirmations"] == 0
                and rpc.call("getwalletinfo")["unbroadcast"] == 1,
                f"broadcast {shown.get('broadcast')}: {shown.get('broadcast_detail')}")
        # The exchange got no usable answer (its own connection broke, or it
        # crashed before it recorded the txid): it sends the request again.
        retry = rpc.call("sendtoaddress", *request)
        c.check("the exchange's retry with the same request id returns the same transaction and builds none",
                retry == first and self.proxy.accepted == accepted + 1,
                f"{retry[:16]}.. again; submissions the node took: {self.proxy.accepted - accepted}")
        try:
            rpc.call("sendtoaddress", lost_to, "0.2", "", "", False, "sim-w1")
            c.check("the same request id for another amount is refused", False, "it sent")
        except RpcError as e:
            c.check("the same request id for another amount is refused", e.code == -8, str(e))
        self.proxy.mode = "pass"
        deadline = time.time() + 60
        while rpc.call("gettransaction", first).get("broadcast") != "accepted" and time.time() < deadline:
            time.sleep(0.3)
        c.check("when the node can be asked again the daemon finds the transaction there and sends nothing twice",
                rpc.call("gettransaction", first).get("broadcast") == "accepted"
                and self.proxy.accepted == accepted + 1 and rpc.call("getwalletinfo")["unbroadcast"] == 0,
                f"submissions the node took: {self.proxy.accepted - accepted}")
        w5 = ex.record_withdrawal({"user4": 10_000_000}, first, seconds)
        self.timings.append(f"a send whose answer was lost took {seconds:.2f} s until the txid was returned")
        self.confirm(self.n1, [first])
        self.step(rpc, ex, "after the withdrawal whose answer was lost")
        again = rpc.call("sendtoaddress", *request)
        paid = [o for o in customer.run("utxos")["outputs"] if o["address"] == lost_to]
        sends = [x for x in rpc.call("listtransactions", "*", 1000)
                 if x["category"] == "send" and x["address"] == lost_to]
        c.check("the customer was paid exactly once",
                again == first and len(paid) == 1 and qubit(paid[0]["amount"]) == 10_000_000
                and len(sends) == 1 and w5["amount"] == 10_000_000,
                f"{len(paid)} output(s) of {qbq(sum(qubit(o['amount']) for o in paid))} QBQ at the customer's address, "
                f"{len(sends)} send in the daemon's list")

        # ---- a client that times out while the withdrawal is signed ----
        # The exchange's HTTP client gives up after half a second (a send
        # takes seconds) and closes the connection; its retry loop sends the
        # same request with the same id until it gets an answer.
        timed_to = customer.run("address", "--label", "timed-out")["address"]
        request = [timed_to, "0.1", "user4 withdrawal 2", "", False, "sim-w2"]
        t = time.time()
        gave_up = rpc.call_and_give_up("sendtoaddress", request, 0.5)
        busy, txid = 0, ""
        while True:
            try:
                txid = rpc.call("sendtoaddress", *request)
                break
            except RpcError as e:
                if e.code == -4 and "being worked on" in e.message and time.time() - t < 300:
                    busy += 1
                    time.sleep(0.2)
                    continue
                txid = f"error {e}"
                break
        seconds = time.time() - t
        c.check("a client that times out during signing gets no answer; its retry with the same request id "
                "is told the send is being worked on, then gets the transaction id",
                gave_up and busy >= 1 and len(txid) == 64,
                f"gave up: {gave_up}, {busy} answer(s) 'being worked on', then {txid[:80]} after {seconds:.2f} s")
        # Whatever the first attempt still did, it did by now.
        time.sleep(3)
        w6 = ex.record_withdrawal({"user4": 10_000_000}, txid, seconds)
        self.timings.append(f"a send whose client gave up after 0.5 s was answered to the retry after {seconds:.2f} s")
        self.confirm(self.n1, [txid])
        self.step(rpc, ex, "after the withdrawal whose client timed out")
        paid = [o for o in customer.run("utxos")["outputs"] if o["address"] == timed_to]
        sends = [x for x in rpc.call("listtransactions", "*", 1000)
                 if x["category"] == "send" and x["address"] == timed_to]
        state = rpc.call("getrequest", "sim-w2")
        c.check("after a client timeout during signing and a retry with the same id the customer was paid exactly once",
                len(paid) == 1 and qubit(paid[0]["amount"]) == 10_000_000 and len(sends) == 1
                and state["state"] == "sent" and state["txid"] == txid and w6["amount"] == 10_000_000,
                f"{len(paid)} output(s) of {qbq(sum(qubit(o['amount']) for o in paid))} QBQ at the customer's address, "
                f"{len(sends)} send in the daemon's list, getrequest {state['state']}")

        # ---- the lock ----
        rpc.call("walletlock")
        try:
            rpc.call("sendtoaddress", customer_address, "0.1")
            c.check("a locked wallet refuses to send", False, "it sent")
        except RpcError as e:
            c.check("a locked wallet refuses to send", e.code == -13, str(e))
        c.check("a locked wallet still hands out addresses and answers getbalance",
                rpc.call("getnewaddress").startswith("dqbq1") and qubit(rpc.call("getbalance")) >= 0)
        ex.ledger_equals_wallet("after the refused send (nothing left the wallet)")
        rpc.call("walletpassphrase", HOT_PASSWORD, 36000)

        # ---- more deposit addresses than one key pool ----
        # Twenty more customers. The one who got the last address pays
        # first, one in the middle pays a block later, the others never.
        late = [f"late{i}" for i in range(1, 21)]
        for u in late:
            address[u] = ex.new_user(u)
        self.fund_customer(customer, COIN)
        self.far_deposit = customer.run("send", address["late20"], "0.25", "--yes")["txid"]
        self.confirm(self.n1, [self.far_deposit])
        near = customer.run("send", address["late10"], "0.15", "--yes")["txid"]
        self.confirm(self.n1, [near])
        self.miner.mine(conf)
        self.step(rpc, ex, "after deposits to addresses beyond the first key pool")
        used = rpc.call("getwalletinfo")["addresses"]
        c.check("deposits to addresses beyond the first key pool are credited",
                ex.balance["late20"] == 25_000_000 and ex.balance["late10"] == 15_000_000
                and used["handed_out"] > int(KEYPOOL) and used["longest_unpaid_run"] < int(LOOKAHEAD),
                f"{used['handed_out']} addresses handed out, paid up to {used['paid_up_to']}, "
                f"longest run never paid {used['longest_unpaid_run']}")

        # ---- a reorganization ----
        self.reorg(rpc, ex, customer, address, conf)

        # ---- a name in its grace period ----
        info = customer.run("name", "resolve", name)
        expiry = info["expiry"]
        c.check("before its expiry the name is active", info["state"] == "active", f"expiry {expiry}")
        if self.n1.height() < expiry:
            print(f"mining to height {expiry} so that the name expires ...", flush=True)
            self.miner.mine_to(expiry)
        self.wait_walletd(rpc, self.n1)
        info = customer.run("name", "resolve", name)
        c.check("after its expiry the name is in its grace period and resolves to nothing",
                info["state"] == "grace" and info["address"] is None, json.dumps(info))
        try:
            rpc.call("sendtoaddress", f"{name}.q", "0.1")
            c.check("a withdrawal to a name in its grace period is refused", False, "it sent")
        except RpcError as e:
            c.check("a withdrawal to a name in its grace period is refused",
                    e.code == -5 and "grace" in e.message, str(e))
        self.step(rpc, ex, "after the refused withdrawal to an expired name")

        # ---- the end: three ways to the same number ----
        self.final(rpc, ex)

        # ---- disaster recovery: the phrase and an empty data directory ----
        self.restore(rpc, ex)

    def restore(self, rpc: Walletd, ex: Exchange) -> None:
        """A second daemon over a wallet file made again from the recovery
        phrase, with nothing else: it must find what the first one has."""
        c = self.checks
        restored_file = self.work / "hot-restored.qbq"
        env = dict(os.environ)
        env["QUBIQOIN_WALLET_PASSWORD"] = HOT_PASSWORD
        made = subprocess.run(
            [str(self.exe("qubiqoin-wallet-cli")), "--network", "devnet", "--json", "--wallet", str(restored_file),
             "--node", self.n1.url, "restore", "--phrase-file", str(self.work / "hot.phrase"), "--birthday", "0"],
            env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if made.returncode != 0:
            raise RuntimeError("the hot wallet could not be restored: " + made.stderr.strip()[:300])
        datadir = self.work / "walletd-restored"
        self.restored_proc = Proc("walletd-restored", [
            str(self.exe("qubiqoin-walletd")), "--network", "devnet", "--datadir", str(datadir),
            "--wallet", str(restored_file), "--node", self.n1.url, "--rpcport", str(RPC2_PORT),
            "--poll-interval-ms", "300", "--keypool", KEYPOOL, "--lookahead", LOOKAHEAD,
            "--stdin-control"],
            self.work / "walletd-restored.log")
        deadline = time.time() + 60
        while not port_open(RPC2_PORT):
            if time.time() > deadline or not self.restored_proc.running():
                raise RuntimeError("the restored wallet daemon did not start")
            time.sleep(0.1)
        rpc2 = Walletd(RPC2_PORT, datadir)
        rpc2.read_cookie()
        t = time.time()
        rpc2.call("walletpassphrase", HOT_PASSWORD, 36000)
        self.wait_walletd(rpc2, self.n1, timeout=900.0)
        seconds = time.time() - t

        def coins(r: Walletd):
            return {(u["txid"], u["vout"], qubit(u["amount"])) for u in r.call("listunspent", 0)}

        def deposits(r: Walletd):
            return {(x["txid"], x["vout"], qubit(x["amount"])) for x in r.call("listtransactions", "*", 100000)
                    if x["category"] == "receive" and x["confirmations"] >= 1}

        ledger = ex.expected_wallet_balance()
        b1, b2 = qubit(rpc.call("getbalance")), qubit(rpc2.call("getbalance"))
        c.check("the hot wallet restored from its recovery phrase agrees with the exchange's ledger",
                b2 == b1 == ledger,
                f"ledger {qbq(ledger)}, first daemon {qbq(b1)}, restored daemon {qbq(b2)}")
        d1, d2 = deposits(rpc), deposits(rpc2)
        c.check("it has the same coins and the same deposits, those beyond the first key pool included",
                coins(rpc2) == coins(rpc) and d2 == d1 and any(x[0] == self.far_deposit for x in d2),
                f"{len(coins(rpc2))} coins, {len(d2)} deposits of {len(d1)}")
        log = (self.work / "walletd-restored.log").read_text(errors="replace")
        c.check("the restored daemon scanned again after it was given the keys of later addresses",
                "scanning the chain again" in log and "the first scan of the chain is complete" in log,
                f"{log.count('scanning the chain again')} repeated scan(s), {seconds:.0f} s until it had everything")
        self.timings.append(f"a restore from the phrase scanned {self.n1.height()} blocks and had everything "
                            f"after {seconds:.1f} s")

    def reorg(self, rpc: Walletd, ex: Exchange, customer: Customer, address: dict, conf: int) -> None:
        c = self.checks
        self.fund_customer(customer, 3 * COIN, coins=2, each=COIN)
        assert self.wait_agree(), "the two nodes agree before they are separated"
        fork_height, fork_hash = self.n1.tip()
        coins = customer.spendable_coins()
        # The largest coin funds the deposit that will be double-spent; the
        # next one funds the deposit that survives.
        doomed_amount = min(70_000_000, coins[0] // 2)
        kept_amount = min(60_000_000, coins[1] // 2)
        # A second device with the same wallet, as it was at the fork point.
        shadow_file = self.work / "customer-shadow.qbq"
        shutil.copyfile(customer.wallet, shadow_file)
        shadow = Customer(self, shadow_file, self.n2)

        # Separate the nodes.
        self.n2.stop()
        before = {u: ex.balance[u] for u in ("user2", "user4")}
        doomed = customer.run("send", address["user2"], qbq(doomed_amount), "--yes")["txid"]
        kept = customer.run("send", address["user4"], qbq(kept_amount), "--yes")["txid"]
        doomed_inputs = {(i["txid"], i["index"]) for i in self.n1.tx(doomed)["inputs"]}
        kept_inputs = {(i["txid"], i["index"]) for i in self.n1.tx(kept)["inputs"]}
        self.confirm(self.n1, [doomed, kept])
        self.miner.mine_to(max(self.n1.height(), fork_height + conf + 1))
        self.step(rpc, ex, "after two deposits on the first branch")
        c.check("both deposits are credited on the first branch",
                ex.balance["user2"] == before["user2"] + doomed_amount
                and ex.balance["user4"] == before["user4"] + kept_amount,
                f"user2 +{qbq(doomed_amount)}, user4 +{qbq(kept_amount)}")
        branch1_height, branch1_tip = self.n1.tip()
        # The total work of the first branch (`GET /v1/header/{height}`).
        branch1_work = int(http_json(f"{self.n1.url}/v1/header/{branch1_height}")["work"])
        cursor_on_branch1 = ex.cursor

        # The other branch: node 2 alone, from the fork point.
        self.n1.stop()
        self.n2.start([])
        c.check("the second node is still at the fork point", self.n2.tip() == (fork_height, fork_hash),
                f"height {self.n2.height()}")
        pay = [shadow.run("mining-address", node=self.n2)["address"],
               shadow.run("mining-address", "--rotate", node=self.n2)["address"]]
        miner2 = Miner(self, "miner-b", self.n2, pay, self.args.threads)
        # The same coin as the doomed deposit, spent to the customer itself.
        own = shadow.run("address", node=self.n2)["address"]
        double = shadow.run("send", own, qbq(doomed_amount), "--yes", node=self.n2)["txid"]
        double_inputs = {(i["txid"], i["index"]) for i in self.n2.tx(double)["inputs"]}
        c.check("the second device spends the coin of one deposit and not of the other",
                bool(double_inputs & doomed_inputs) and not (double_inputs & kept_inputs),
                f"conflicts with {doomed[:12]}")
        self.confirm(self.n2, [double], miner=miner2)
        # A chain wins by work, not by length: the first block here comes
        # minutes after the fork, which lowers the difficulty of the next
        # ones, so this branch needs more blocks than the other to carry
        # more work.
        while True:
            h = self.n2.height()
            work = int(http_json(f"{self.n2.url}/v1/header/{h}")["work"])
            if work > branch1_work and h > branch1_height:
                break
            miner2.mine(1)
        branch2_height, branch2_tip = self.n2.tip()
        c.check("the second branch carries more work than the first",
                work > branch1_work, f"{branch2_height - fork_height} blocks against "
                f"{branch1_height - fork_height}, work {work} against {branch1_work}")
        miner2.stop()

        # Join the nodes: node 1 comes back with its shorter branch.
        self.n1.start([N2_P2P])
        c.check("the first node moves to the longer branch", self.wait_agree(180),
                f"node1 {self.n1.height()}, node2 {self.n2.height()}")
        self.wait_walletd(rpc, self.n1)
        r = ex.poll()
        removed = {(t["txid"], t["category"]) for t in r.get("removed", [])}
        c.check("listsinceblock with a block of the abandoned branch lists both deposits in removed",
                (doomed, "receive") in removed and (kept, "receive") in removed,
                f"{len(r.get('removed', []))} removed, cursor was {cursor_on_branch1[:12]}")
        c.check("the exchange reversed both credits",
                ex.balance["user2"] == before["user2"] and ex.balance["user4"] == before["user4"],
                f"user2 {qbq(ex.balance['user2'])}, user4 {qbq(ex.balance['user4'])}")
        ex.ledger_equals_wallet("after the reorganization")
        c.check("the abandoned tip is not on the chain any more",
                self.n1.block(branch1_height)["hash"] != branch1_tip and self.n1.tip()[1] == branch2_tip)

        # The customer's first device follows; its wallet hands the
        # transactions of the abandoned blocks to the node again.
        customer.run("sync")
        self.confirm(self.n1, [kept])
        self.miner.mine(conf)
        assert self.wait_agree(), "the two nodes agree after the reorganization"
        self.step(rpc, ex, "after the surviving deposit was mined again")
        c.check("the deposit that was mined again is credited again, once",
                ex.balance["user4"] == before["user4"] + kept_amount,
                f"user4 {qbq(ex.balance['user4'])}")
        c.check("the double-spent deposit stays reversed",
                ex.balance["user2"] == before["user2"]
                and self.n1.tx(doomed) is None
                and rpc.call("gettransaction", doomed)["confirmations"] == 0,
                f"user2 {qbq(ex.balance['user2'])}")
        c.check("the node has the double spend in a block",
                (self.n1.tx(double) or {}).get("status") == "confirmed")

    def final(self, rpc: Walletd, ex: Exchange) -> None:
        c = self.checks
        ledger = ex.expected_wallet_balance()
        wallet = qubit(rpc.call("getbalance"))
        trusted = qubit(rpc.call("getbalances")["mine"]["trusted"])
        coins = sum(qubit(u["amount"]) for u in rpc.call("listunspent", 0))
        users = ex.credited_total()
        # Independent recomputation from the node's blocks. An output belongs
        # to the exchange if it pays a deposit address, or if it is the
        # change of a transaction that spends one of the exchange's outputs
        # (every other output of such a transaction is a known recipient of
        # a withdrawal).
        withdrawals = {w["txid"]: w for w in ex.withdrawals}
        owned: dict[tuple[str, int], int] = {}
        height = self.n1.height()
        txs = 0
        for h in range(1, height + 1):
            for summary in self.n1.block(h)["txs"]:
                tx = self.n1.tx(summary["txid"])
                txs += 1
                spends = [(i["txid"], i["index"]) for i in tx["inputs"] if (i["txid"], i["index"]) in owned]
                for key in spends:
                    del owned[key]
                for o in tx["outputs"]:
                    if o["address"] in ex.address_user:
                        owned[(tx["txid"], o["index"])] = o["value"]
                if spends:
                    assert tx["txid"] in withdrawals, "an unknown transaction spent the exchange's coins"
                    # The recipients come first; an output after them is the
                    # change (there is none when it would have been dust).
                    for o in tx["outputs"][withdrawals[tx["txid"]]["outputs"]:]:
                        owned[(tx["txid"], o["index"])] = o["value"]
        recomputed = sum(owned.values())
        c.check("the exchange ledger, getbalance, getbalances and listunspent agree",
                ledger == wallet == trusted == coins,
                f"ledger {qbq(ledger)}, getbalance {qbq(wallet)}, trusted {qbq(trusted)}, coins {qbq(coins)}")
        c.check("a recomputation from the node's block data gives the same balance",
                recomputed == wallet, f"{qbq(recomputed)} from {txs} transactions in {height} blocks")
        c.check("users' balances are the wallet's balance plus the network fees the exchange paid",
                users == wallet + ex.fees,
                f"users {qbq(users)}, wallet {qbq(wallet)}, fees {qbq(ex.fees)}")
        print("exchange events: " + "; ".join(ex.events), flush=True)

    def stop_all(self) -> None:
        codes = {}
        if self.miner:
            codes["miner"] = self.miner.stop()
        if self.walletd_proc:
            codes["walletd"] = self.walletd_proc.stop()
        if self.restored_proc:
            codes["walletd-restored"] = self.restored_proc.stop()
        if self.proxy:
            self.proxy.stop()
        codes["node1"] = self.n1.stop()
        codes["node2"] = self.n2.stop()
        time.sleep(0.5)
        flat = []
        for v in codes.values():
            flat += v if isinstance(v, list) else [v]
        self.checks.check("every process stopped with exit status 0", all(x == 0 for x in flat), str(codes))
        self.checks.check("no test port is left open", not any(port_open(p) for p in ALL_PORTS))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--bin", default="target/release", help="directory of the release binaries")
    ap.add_argument("--work", default="", help="working directory (default: a temporary one)")
    ap.add_argument("--users", type=int, default=5)
    ap.add_argument("--confirmations", type=int, default=2,
                    help="confirmations before a deposit is credited")
    ap.add_argument("--threads", type=int, default=3, help="CPU threads per miner process")
    ap.add_argument("--port-base", type=int, default=0,
                    help="use the eight loopback ports from this one on instead of "
                         "42680 to 42685, 42790 and 42791")
    a = ap.parse_args()
    if a.users < 5:
        ap.error("the scenario needs at least 5 users")
    global N1_P2P, N1_API, N2_P2P, N2_API, RPC_PORT, PROXY_PORT, RPC2_PORT, ALL_PORTS
    if a.port_base:
        if not 1024 <= a.port_base <= 65535 - 7:
            ap.error("--port-base must be between 1024 and 65528")
        b = a.port_base
        N1_P2P, N1_API, N2_P2P, N2_API = b, b + 1, b + 2, b + 3
        RPC_PORT, PROXY_PORT, RPC2_PORT = b + 5, b + 6, b + 7
        ALL_PORTS = [N1_P2P, N1_API, N2_P2P, N2_API, RPC_PORT, PROXY_PORT, RPC2_PORT]
    if any(port_open(p) for p in ALL_PORTS):
        print(f"a port of the simulation ({', '.join(map(str, ALL_PORTS))}) is in use; nothing was started")
        return 2
    sim = Sim(a)
    try:
        sim.run()
    except Exception as e:  # noqa: BLE001
        sim.checks.check("the run completed without an exception", False, repr(e))
    finally:
        sim.stop_all()
    for line in sim.timings:
        print(line)
    # The logs must not hold a password.
    leaked = []
    for log in sim.work.glob("*.log"):
        text = log.read_text(errors="replace")
        if HOT_PASSWORD in text or CUSTOMER_PASSWORD in text:
            leaked.append(log.name)
    sim.checks.check("no log holds a wallet password", not leaked, ", ".join(leaked))
    failed = sim.checks.failed
    total = len(sim.checks.results)
    print(f"\n{total - len(failed)} passed, {len(failed)} failed in {time.time() - sim.started:.0f} s")
    (sim.work / "result.json").write_text(json.dumps(
        [{"check": n, "pass": ok, "detail": d} for n, ok, d in sim.checks.results], indent=2))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
