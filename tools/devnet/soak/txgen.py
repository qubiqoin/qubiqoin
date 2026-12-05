#!/usr/bin/env python3
"""Continuous transactions for the soak test (tools/devnet/soak.py).

Runs in the walletd container of the soak (qbq-soak-x-walletd), which shares the network namespace
of one soak node: that node's API is http://127.0.0.1:42334, and the wallet
daemon and the command-line wallets treat it as their own local node.

Three wallets, made by qubiqoin-wallet-cli with obviously fake TEST
passwords (not secrets; never printed):

  cust-a  a customer; a soak miner pays its mining address. It deposits to
          the exchange and owns the Q-ID name;
  cust-b  a customer that receives the exchange's withdrawals; the name
          resolves to one of its addresses;
  hot     the exchange's hot wallet, served by qubiqoin-walletd.

The exchange's books are the exchange simulator's (tools/exchange-sim,
class Exchange): deposits found with listsinceblock, credited at
--confirmations, reversed when a reorganization removes them; after every
poll the books must equal getbalance. Withdrawals go to fresh cust-b
addresses (sendtoaddress, sendmany) and to the name (sendtoaddress
"<name>.q"), always with a request id. The name is committed, registered,
renewed before it expires and registered again if it ever lapses.

Commands:

  txgen.py init     make the wallets (offline); print the mining address as JSON
  txgen.py run      start the daemon and transact until SIGTERM
  txgen.py headers  print main-chain headers of the local node as JSON lines

Every line this program writes starts with "txgen " and is one JSON object;
the daemon's own log lines are passed through unchanged. State is kept in
--work (a volume) so that the container can be restarted at any time.
Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import random
import signal
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from decimal import Decimal
from pathlib import Path

HERE = Path(__file__).resolve().parent
for cand in (HERE.parents[1] / "exchange-sim", Path("/opt/qubiqoin/tools/exchange-sim")):
    if (cand / "exchange_sim.py").is_file():
        sys.path.insert(0, str(cand))
        break
from exchange_sim import COIN, Exchange, RpcError, Walletd, qbq, qubit  # noqa: E402

NODE = "http://127.0.0.1:42334"
RPC_PORT = 42335
# TEST passwords: not secrets, never printed.
PASSWORDS = {
    "cust-a": "TEST-soak-customer-a-not-a-secret-1",
    "cust-b": "TEST-soak-customer-b-not-a-secret-2",
    "hot": "TEST-soak-hot-wallet-not-a-secret-3",
}
NAME = "soakpay"
USERS = [f"user{i:02d}" for i in range(1, 11)]
STOP = False


def emit(event: str, **kw) -> None:
    kw = {"t": round(time.time(), 3), "event": event, **kw}
    print("txgen " + json.dumps(kw, default=str, sort_keys=True), flush=True)


def on_term(*_):
    global STOP
    STOP = True


class CliError(Exception):
    pass


class Cli:
    def __init__(self, work: Path):
        self.work = work

    def wallet(self, who: str) -> Path:
        return self.work / f"{who}.qbq"

    def __call__(self, who: str, *args: str, offline: bool = False, timeout: float = 900):
        env = dict(os.environ)
        env["QUBIQOIN_WALLET_PASSWORD"] = PASSWORDS[who]
        cmd = ["qubiqoin-wallet-cli", "--network", "devnet", "--json", "--wallet", str(self.wallet(who))]
        cmd += ["--offline"] if offline else ["--node", NODE]
        cmd += list(args)
        t0 = time.time()
        try:
            p = subprocess.run(cmd, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                               timeout=timeout)
        except subprocess.TimeoutExpired:
            raise CliError(f"{who} {args[0]}: no answer within {timeout:.0f} s")
        dt = time.time() - t0
        if p.returncode != 0:
            raise CliError(f"{who} {' '.join(args[:2])}: exit {p.returncode} after {dt:.1f} s: "
                           f"{p.stderr.strip()[:300]}")
        out = json.loads(p.stdout) if p.stdout.strip() else {}
        return out, dt


def http_json(path: str, timeout: float = 15.0):
    with urllib.request.urlopen(NODE + path, timeout=timeout) as r:
        return json.loads(r.read().decode())


def node_tx(txid: str):
    try:
        return http_json(f"/v1/tx/{txid}")
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        raise


def port_open(port: int) -> bool:
    with socket.socket() as s:
        s.settimeout(0.3)
        return s.connect_ex(("127.0.0.1", port)) == 0


# ---------------------------------------------------------------- state --

def load_state(work: Path) -> dict:
    p = work / "state.json"
    return json.loads(p.read_text()) if p.is_file() else {}


def save_state(work: Path, st: dict) -> None:
    tmp = work / "state.json.tmp"
    tmp.write_text(json.dumps(st, default=str, indent=1))
    os.replace(tmp, work / "state.json")


def ex_to_state(ex: Exchange) -> dict:
    return {
        "address_user": ex.address_user,
        "balance": ex.balance,
        "deposits": {f"{k[0]}:{k[1]}": v for k, v in ex.deposits.items()},
        "cursor": ex.cursor,
        "withdrawn": ex.withdrawn,
        "fees": ex.fees,
        "withdrawals": ex.withdrawals,
    }


def ex_from_state(ex: Exchange, d: dict) -> None:
    ex.address_user = d.get("address_user", {})
    ex.balance = d.get("balance", {})
    ex.deposits = {}
    for k, v in d.get("deposits", {}).items():
        txid, vout = k.rsplit(":", 1)
        ex.deposits[(txid, int(vout))] = v
    ex.cursor = d.get("cursor", "")
    ex.withdrawn = d.get("withdrawn", 0)
    ex.fees = d.get("fees", 0)
    ex.withdrawals = d.get("withdrawals", [])


class NullChecks:
    """Exchange wants a Checks object; the soak reports through emit()."""

    def check(self, name, ok, detail=""):
        return bool(ok)


# ----------------------------------------------------------------- init --

def cmd_init(a) -> int:
    work = Path(a.work)
    work.mkdir(parents=True, exist_ok=True)
    st = load_state(work)
    cli = Cli(work)
    if not st:
        for who in ("cust-a", "cust-b", "hot"):
            if not cli.wallet(who).exists():
                cli(who, "new", "--phrase-out", str(work / f"{who}.phrase"), "--birthday", "0", offline=True)
        mining, _ = cli("cust-a", "mining-address", offline=True)
        st = {"created": time.time(), "miner_address": mining["address"], "counters": {}}
        save_state(work, st)
    print(json.dumps({"miner_address": st["miner_address"]}))
    return 0


# ------------------------------------------------------------------ run --

class Runner:
    def __init__(self, a):
        self.a = a
        self.work = Path(a.work)
        self.cli = Cli(self.work)
        self.st = load_state(self.work)
        if not self.st:
            raise SystemExit("no state: run `txgen.py init` first")
        self.c = self.st.setdefault("counters", {})
        self.proc = None
        self.rpc = None
        self.ex = None
        self.cycle = int(self.st.get("cycle", 0))
        self.name = self.st.setdefault("name", {"state": "none"})
        self.rng = random.Random(int(time.time()))

    def count(self, key: str, n: int = 1) -> None:
        self.c[key] = self.c.get(key, 0) + n

    # -- the daemon --------------------------------------------------------

    def start_walletd(self) -> None:
        datadir = self.work / "walletd"
        datadir.mkdir(exist_ok=True)
        args = ["qubiqoin-walletd", "--network", "devnet", "--datadir", str(datadir),
                "--wallet", str(self.cli.wallet("hot")), "--node", NODE, "--rpcport", str(RPC_PORT),
                "--poll-interval-ms", "1000", "--keypool", "20", "--lookahead", "50", "--stdin-control"]
        self.proc = subprocess.Popen(args, stdin=subprocess.PIPE)
        deadline = time.time() + 120
        while not port_open(RPC_PORT):
            if self.proc.poll() is not None:
                raise RuntimeError(f"qubiqoin-walletd exited with {self.proc.returncode}")
            if time.time() > deadline:
                raise RuntimeError("qubiqoin-walletd did not open its port within 120 s")
            time.sleep(0.2)
        self.rpc = Walletd(RPC_PORT, datadir)
        self.rpc.read_cookie()
        self.unlock()
        self.count("walletd_starts")
        emit("walletd_started", starts=self.c["walletd_starts"])

    def unlock(self) -> None:
        self.rpc.call("walletpassphrase", PASSWORDS["hot"], 7 * 86400)

    def stop_walletd(self) -> int | None:
        if not self.proc or self.proc.poll() is not None:
            return self.proc.returncode if self.proc else None
        try:
            self.proc.stdin.write(b"stop\n")
            self.proc.stdin.flush()
        except OSError:
            pass
        try:
            return self.proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            return self.proc.wait()

    def wait_synced(self, timeout: float) -> tuple[bool, dict]:
        deadline = time.time() + timeout
        info, last = {}, {}
        while time.time() < deadline and not STOP:
            try:
                info = http_json("/v1/info")
                w = self.rpc.call("getwalletinfo", timeout=60)
                last = w.get("lastprocessedblock") or {}
                if (last.get("hash") == info["tip"] and last.get("height") == info["height"]
                        and w["scanning"] is False and w["first_scan"]["active"] is False):
                    return True, info
            except (OSError, ValueError, RpcError, KeyError):
                pass
            time.sleep(1.0)
        return False, info

    # -- the books ---------------------------------------------------------

    def ledger_check(self) -> dict:
        """Poll, then compare the exchange's books with getbalance. A
        difference is looked at again 20 s later (with the daemon at the
        node's tip again) before it is reported."""
        result = {}
        for attempt in (1, 2):
            before = len(self.ex.events)
            self.ex.poll()
            for e in self.ex.events[before:]:
                if e.startswith("reversed"):
                    self.count("deposit_reversals")
                elif e.startswith("credited"):
                    self.count("deposit_credits")
                emit("books", what=e)
            wallet = qubit(self.rpc.call("getbalance"))
            mine = self.ex.expected_wallet_balance()
            result = {"ok": wallet == mine, "ledger": qbq(mine), "getbalance": qbq(wallet), "attempt": attempt}
            if wallet == mine or attempt == 2:
                break
            time.sleep(20)
            self.wait_synced(60)
        if not result["ok"]:
            self.count("ledger_mismatches")
            unconfirmed = [w["txid"] for w in self.ex.withdrawals if w.get("confirmations", 0) < 1]
            emit("ledger_mismatch", **result, deposits=len(self.ex.deposits),
                 unconfirmed_withdrawals=unconfirmed[:20], withdrawn=qbq(self.ex.withdrawn),
                 fees=qbq(self.ex.fees), cursor=self.ex.cursor)
        return result

    def withdrawable_user(self, amount: int) -> str | None:
        rich = sorted(self.ex.balance.items(), key=lambda kv: -kv[1])
        return rich[0][0] if rich and rich[0][1] >= amount else None

    # -- actions -----------------------------------------------------------

    def deposit(self) -> None:
        bal, _ = self.cli("cust-a", "balance")
        available = qubit(bal["balance"]["available"])
        amount = self.rng.randrange(30, 121) * COIN // 100
        if available < amount + COIN // 10:
            self.count("deposit_skipped_no_funds")
            emit("skip", action="deposit", why=f"cust-a has {qbq(available)} available")
            return
        user = self.rng.choice(USERS)
        addr = next(a for a, u in self.ex.address_user.items() if u == user)
        out, dt = self.cli("cust-a", "send", addr, qbq(amount), "--yes")
        self.count("deposits_sent")
        emit("deposit", txid=out.get("txid"), user=user, amount=qbq(amount), cli_seconds=round(dt, 2))

    def _withdraw(self, kind: str, outputs: dict[str, int], dest) -> dict | None:
        total = sum(outputs.values())
        user = self.withdrawable_user(total)
        if user is None:
            self.count("withdrawal_skipped_no_balance")
            emit("skip", action=f"withdrawal-{kind}", why="no user has enough credited balance")
            return None
        self.count("request_ids")
        rid = f"soak-w-{self.c['request_ids']}"
        t0 = time.time()
        result = None
        for attempt in (1, 2):
            try:
                if kind == "many":
                    result = self.rpc.call("sendmany", "", {k: qbq(v) for k, v in outputs.items()},
                                           1, "", [], rid, timeout=900)
                else:
                    result = self.rpc.call("sendtoaddress", dest, qbq(total), f"{kind} withdrawal", "",
                                           False, rid, timeout=900)
                break
            except RpcError as e:
                if e.code == -4 and attempt == 1:
                    time.sleep(5)
                    continue
                raise
            except OSError:
                if attempt == 1:  # no answer: the same request id again
                    self.count("withdrawal_retries_same_id")
                    time.sleep(5)
                    continue
                raise
        dt = time.time() - t0
        txid = result["txid"] if isinstance(result, dict) else result
        w = self.ex.record_withdrawal({user: total}, txid, dt, outputs=len(outputs))
        w.update(kind=kind, request_id=rid, sent_at=time.time(), user=user,
                 destinations=list(outputs) if kind != "name" else [dest], confirmations=0)
        if isinstance(result, dict):
            w["resolved_address"] = result.get("address")
        self.count(f"withdrawals_{kind}")
        emit("withdrawal", kind=kind, txid=txid, amount=qbq(total), user=user, inputs=w["inputs"],
             fee=qbq(w["fee"]), rpc_seconds=round(dt, 2), request_id=rid,
             resolved_address=w.get("resolved_address"))
        return w

    def withdraw_address(self) -> None:
        addr, _ = self.cli("cust-b", "address", "--label", "withdrawal")
        amount = self.rng.randrange(5, 31) * COIN // 100
        self._withdraw("address", {addr["address"]: amount}, addr["address"])

    def withdraw_many(self) -> None:
        outs = {}
        for _ in range(self.rng.randrange(2, 4)):
            addr, _ = self.cli("cust-b", "address", "--label", "withdrawal-many")
            outs[addr["address"]] = self.rng.randrange(3, 16) * COIN // 100
        self._withdraw("many", outs, None)

    def withdraw_name(self, height: int) -> None:
        n = self.name
        if n.get("state") != "active" or n.get("expiry", 0) - height <= 3:
            self.count("name_payment_skipped_not_active")
            emit("skip", action="withdrawal-name", why=f"name state {n.get('state')}, expiry {n.get('expiry')}")
            return
        amount = self.rng.randrange(5, 21) * COIN // 100
        try:
            w = self._withdraw("name", {f"{NAME}.q": amount}, f"{NAME}.q")
        except RpcError as e:
            if e.code == -5:
                self.count("name_payment_refused")
                emit("name_payment_refused", error=str(e), name_state=n)
                return
            raise
        if w and w.get("resolved_address") != n.get("target"):
            self.count("name_payment_wrong_address")
            emit("name_payment_wrong_address", txid=w["txid"], resolved=w.get("resolved_address"),
                 expected=n.get("target"))

    # -- the name ----------------------------------------------------------

    def name_maintenance(self, height: int) -> None:
        n = self.name
        listing, _ = self.cli("cust-a", "name", "list")
        mine = {x["name"]: x for x in listing.get("names", [])}
        commits = {x["name"]: x for x in listing.get("open_commitments", [])}
        entry = mine.get(f"{NAME}.q")
        if "target" not in n:
            t, _ = self.cli("cust-b", "address", "--label", "name-target")
            n["target"] = t["address"]
        if entry:
            was = n.get("state")
            n.update(state=entry["state"], expiry=entry["expiry"], registered=entry.get("registered"))
            if entry.get("target") and entry["target"] != n["target"]:
                emit("name_target_differs", listed=entry["target"], expected=n["target"])
            if was in ("committed", "registering") and entry["state"] == "active":
                self.count("name_registrations")
                emit("name", step="registered", expiry=entry["expiry"], height=height)
            pending = n.get("renew_txid")
            if pending and (node_tx(pending) or {}).get("status") == "confirmed":
                n.pop("renew_txid", None)
                pending = None
            if not pending and (entry["state"] == "grace" or entry["expiry"] - height < self.a.renew_margin):
                out, dt = self.cli("cust-a", "name", "renew", NAME, "--yes")
                n["renew_txid"] = out.get("txid")
                self.count("name_renewals")
                emit("name", step="renew", txid=out.get("txid"), expiry=entry["expiry"], height=height,
                     state=entry["state"], cli_seconds=round(dt, 2))
            return
        # Not (or no longer) registered.
        if n.get("state") in ("active", "grace"):
            self.count("name_lapses")
            emit("name", step="lapsed", height=height, last=dict(n))
            n.update(state="none")
            n.pop("renew_txid", None)
        c = commits.get(f"{NAME}.q")
        if n.get("state") == "registering":
            if (node_tx(n.get("register_txid", "")) or {}).get("status") == "confirmed" or \
                    time.time() - n.get("register_at", 0) < 900:
                return
            n["state"] = "committed" if c else "none"
        if c is None:
            if n.get("state") == "committed" and time.time() - n.get("commit_at", 0) < 900:
                return  # the pre-commitment is not in a block yet
            bal, _ = self.cli("cust-a", "balance")
            if qubit(bal["balance"]["available"]) < 2 * COIN:
                emit("skip", action="name-commit", why="cust-a has less than 2 QBQ")
                return
            out, dt = self.cli("cust-a", "name", "commit", NAME, "--target", n["target"], "--yes")
            n.update(state="committed", commit_txid=out.get("txid"), commit_at=time.time())
            self.count("name_commits")
            emit("name", step="commit", txid=out.get("txid"), height=height, cli_seconds=round(dt, 2))
            return
        if c.get("register_from") is not None and height >= c["register_from"]:
            out, dt = self.cli("cust-a", "name", "register", NAME, "--target", n["target"], "--yes")
            n.update(state="registering", register_txid=out.get("txid"), register_at=time.time())
            emit("name", step="register", txid=out.get("txid"), height=height, cli_seconds=round(dt, 2))

    # -- withdrawals after the fact ----------------------------------------

    def follow_withdrawals(self) -> None:
        now = time.time()
        for w in self.ex.withdrawals:
            if w.get("final") or w.get("abandoned"):
                continue
            try:
                tx = self.rpc.call("gettransaction", w["txid"])
            except RpcError as e:
                emit("error", step="gettransaction", txid=w["txid"], error=str(e))
                continue
            conf = tx.get("confirmations", 0)
            if conf >= 1 and not w.get("first_confirmed_at"):
                w["first_confirmed_at"] = now
                w["confirm_seconds"] = round(now - w.get("sent_at", now), 1)
            w["confirmations"] = conf
            w["broadcast"] = tx.get("broadcast")
            if conf >= 6:
                w["final"] = True
                self.count("withdrawals_final")
                if w["kind"] == "name":
                    paid = node_tx(w["txid"]) or {}
                    ok = any(o.get("address") == w.get("resolved_address") for o in paid.get("outputs", []))
                    self.count("name_payments_verified" if ok else "name_payments_not_at_target")
                continue
            if tx.get("broadcast") == "rejected" and now - w.get("sent_at", now) > 600:
                try:
                    self.rpc.call("abandontransaction", w["txid"])
                except RpcError as e:
                    emit("error", step="abandontransaction", txid=w["txid"], error=str(e))
                    continue
                # The exchange books the withdrawal back to its user.
                self.ex.balance[w["user"]] += w["amount"]
                self.ex.withdrawn -= w["amount"]
                self.ex.fees -= w["fee"]
                w["abandoned"] = True
                self.count("withdrawals_abandoned")
                emit("withdrawal_abandoned", txid=w["txid"], detail=tx.get("broadcast_detail"))
            elif conf < 1 and now - w.get("sent_at", now) > 1800 and not w.get("late_reported"):
                w["late_reported"] = True
                self.count("withdrawals_unconfirmed_30min")
                emit("withdrawal_late", txid=w["txid"], broadcast=tx.get("broadcast"),
                     detail=tx.get("broadcast_detail"), in_node=(node_tx(w["txid"]) or {}).get("status"))

    def verify_receipts(self) -> None:
        """cust-b must have every confirmed withdrawal to its addresses."""
        hist, dt = self.cli("cust-b", "history", "--limit", "100000")
        got = {x["txid"] for x in hist.get("transactions", []) if x.get("status") == "confirmed"}
        missing = [w["txid"] for w in self.ex.withdrawals
                   if w.get("final") and not w.get("abandoned") and w["txid"] not in got]
        self.c["receipts_checked"] = sum(1 for w in self.ex.withdrawals if w.get("final"))
        self.c["receipts_missing"] = len(missing)
        emit("receipts", final=self.c["receipts_checked"], missing=missing[:20], cli_seconds=round(dt, 2))

    # -- the loop ----------------------------------------------------------

    def run(self) -> int:
        signal.signal(signal.SIGTERM, on_term)
        signal.signal(signal.SIGINT, on_term)
        self.start_walletd()
        self.ex = Exchange(self.rpc, NullChecks(), self.a.confirmations)
        ex_from_state(self.ex, self.st.get("exchange", {}))
        if not self.ex.address_user:
            for u in USERS:
                self.ex.new_user(u)
            emit("users", count=len(USERS))
        actions = ["deposit", "withdraw_address", "deposit", "withdraw_many", "withdraw_name"]
        last_ledger = None
        while not STOP:
            t0 = time.time()
            self.cycle += 1
            step = "sync"
            try:
                if self.proc.poll() is not None:
                    emit("error", step="walletd", error=f"qubiqoin-walletd exited with {self.proc.returncode}")
                    self.count("walletd_exits")
                    self.start_walletd()
                synced, info = self.wait_synced(90)
                height = info.get("height", 0) if info else 0
                if not synced:
                    self.count("cycles_not_synced")
                    emit("status", cycle=self.cycle, synced=False, height=height, counters=self.c)
                else:
                    w = self.rpc.call("getwalletinfo")
                    if w.get("unlocked_until", 0) < time.time() + 3600:
                        self.unlock()
                    step = "books"
                    last_ledger = self.ledger_check()
                    step = "follow"
                    self.follow_withdrawals()
                    if self.cycle % 3 == 1:
                        step = "name"
                        self.name_maintenance(height)
                    step = actions[self.cycle % len(actions)]
                    if step == "withdraw_name":
                        self.withdraw_name(height)
                    else:
                        getattr(self, step)()
                    if self.cycle % 10 == 0:
                        step = "receipts"
                        self.verify_receipts()
                    bal, _ = self.cli("cust-a", "balance")
                    emit("status", cycle=self.cycle, synced=True, height=height, ledger=last_ledger,
                         deposits=len(self.ex.deposits), withdrawals=len(self.ex.withdrawals),
                         unbroadcast=w.get("unbroadcast"), name=self.name,
                         cust_a_available=bal["balance"]["available"],
                         users_total=qbq(self.ex.credited_total()), counters=self.c,
                         cycle_seconds=round(time.time() - t0, 1))
            except (CliError, RpcError, OSError, ValueError, KeyError, RuntimeError) as e:
                self.count("errors")
                self.count(f"errors_{step}")
                emit("error", step=step, error=f"{type(e).__name__}: {e}"[:500])
            self.st.update(cycle=self.cycle, exchange=ex_to_state(self.ex), name=self.name, counters=self.c)
            save_state(self.work, self.st)
            while not STOP and time.time() - t0 < self.a.cycle:
                time.sleep(0.5)
        code = self.stop_walletd()
        save_state(self.work, self.st)
        emit("stopped", walletd_exit=code, counters=self.c)
        return 0


def cmd_run(a) -> int:
    return Runner(a).run()


def cmd_headers(a) -> int:
    top = a.to if a.to is not None else http_json("/v1/info")["height"]
    for h in range(a.from_, top + 1):
        x = http_json(f"/v1/header/{h}")
        rec = {"height": h, "hash": x["hash"], "time": x.get("timestamp", x.get("time")),
               "difficulty": x["difficulty"], "work": x["work"]}
        if a.txs:
            rec["txs"] = len(http_json(f"/v1/block/{h}").get("txs", []))
        print(json.dumps(rec), flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--work", default="/work")
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("init")
    r = sub.add_parser("run")
    r.add_argument("--cycle", type=float, default=60.0, help="seconds per cycle")
    r.add_argument("--confirmations", type=int, default=3)
    r.add_argument("--renew-margin", type=int, default=30,
                   help="renew the name when it has fewer than this many blocks left")
    h = sub.add_parser("headers")
    h.add_argument("--from", dest="from_", type=int, default=1)
    h.add_argument("--to", type=int, default=None)
    h.add_argument("--txs", action="store_true", help="also count each block's transactions")
    a = ap.parse_args()
    return {"init": cmd_init, "run": cmd_run, "headers": cmd_headers}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
