#!/usr/bin/env python3
"""Local devnet smoke test with the real binaries.

Starts N `qubiqoind` nodes on loopback (devnet, no seeds), points the real
`qubiqoin-miner` at the first one, and checks from the outside, through the
public API only, that:

  * blocks are produced and every node reports the same tip hash;
  * the supply invariant holds on every node:
        issued == pool + unpaid_credits + utxo_total
  * issued equals the emission schedule for the reported height;
  * payouts appear;
  * after one node is stopped and restarted it catches up to the same tip;
  * after the FIRST node (the one the others were pointed at) is stopped,
    the remaining nodes still agree with each other, and a brand-new node
    that is given only a survivor's address syncs the whole chain;
  * every process stops cleanly on the line `stop` (exit status 0).

Nothing here touches mainnet or any public host. Standard library only.

    python tools/devnet/smoke.py --bin target/release --work .local/devnet/smoke

Exit status 0 means every check passed. The payout address used is derived
from a fixed public label, not from a key: coins mined here are unspendable
test coins on a throwaway devnet.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools" / "refimpl"))
from qbqref.address import encode_address  # noqa: E402

COIN = 100_000_000
HALVING = 2_100_000


def subsidy(height: int) -> int:
    if height == 0:
        return 0
    era = (height - 1) // HALVING
    return 0 if era >= 64 else (5 * COIN) >> era


def issued_through(height: int) -> int:
    # Heights in a smoke test are far below the first halving.
    assert height < HALVING
    return 5 * COIN * height


class Proc:
    def __init__(self, name: str, args: list[str], log: Path):
        self.name = name
        self.log = open(log, "ab")
        self.p = subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=self.log,
            stderr=subprocess.STDOUT,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )

    def stop(self, timeout: float = 30.0) -> int | None:
        """Ask the process to stop with the documented `stop` line."""
        if self.p.poll() is None:
            try:
                self.p.stdin.write(b"stop\n")
                self.p.stdin.flush()
            except OSError:
                pass
            try:
                self.p.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                self.p.kill()
                self.p.wait()
                self.log.close()
                return None  # had to be killed: reported as a failure
        self.log.close()
        return self.p.returncode


def get(url: str, timeout: float = 5.0):
    with urllib.request.urlopen(url, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8"))


def try_get(url: str):
    try:
        return get(url)
    except (urllib.error.URLError, OSError, ValueError):
        return None


class Net:
    def __init__(self, bin_dir: Path, work: Path, base_port: int):
        self.bin = bin_dir
        self.work = work
        self.base = base_port
        self.nodes: dict[int, Proc] = {}
        self.results: list[tuple[str, bool, str]] = []

    def ports(self, i: int) -> tuple[int, int]:
        return self.base + 10 * i, self.base + 10 * i + 1

    def api(self, i: int) -> str:
        return f"http://127.0.0.1:{self.ports(i)[1]}"

    def start_node(self, i: int, peers: list[int]) -> None:
        p2p, rpc = self.ports(i)
        data = self.work / f"node{i}"
        data.mkdir(parents=True, exist_ok=True)
        exe = self.bin / ("qubiqoind.exe" if os.name == "nt" else "qubiqoind")
        args = [
            str(exe), "--network", "devnet", "--data-dir", str(data),
            "--listen", f"127.0.0.1:{p2p}", "--rpc", f"127.0.0.1:{rpc}",
            "--no-seeds", "--allow-private-peers", "--stdin-control",
        ]
        for j in peers:
            args += ["--peer", f"127.0.0.1:{self.ports(j)[0]}"]
        self.nodes[i] = Proc(f"node{i}", args, self.work / f"node{i}.log")
        deadline = time.time() + 30
        while time.time() < deadline:
            if try_get(self.api(i) + "/v1/info") is not None:
                return
            if self.nodes[i].p.poll() is not None:
                break
            time.sleep(0.3)
        raise RuntimeError(f"node{i} did not answer on its API")

    def info(self, i: int):
        return try_get(self.api(i) + "/v1/info")

    def wait_height(self, i: int, height: int, timeout: float) -> bool:
        deadline = time.time() + timeout
        while time.time() < deadline:
            inf = self.info(i)
            if inf and inf.get("height", -1) >= height:
                return True
            time.sleep(0.5)
        return False

    def wait_agree(self, ids: list[int], timeout: float) -> tuple[bool, str]:
        deadline = time.time() + timeout
        last = ""
        while time.time() < deadline:
            infos = [self.info(i) for i in ids]
            if all(infos):
                tips = {(x["height"], x["tip"]) for x in infos}
                last = ", ".join(f"node{i}@{x['height']}" for i, x in zip(ids, infos))
                if len(tips) == 1:
                    return True, last
            time.sleep(0.5)
        return False, last

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.results.append((name, ok, detail))
        print(f"[{'PASS' if ok else 'FAIL'}] {name}" + (f": {detail}" if detail else ""), flush=True)
        return ok

    def supply_ok(self, i: int) -> tuple[bool, str]:
        s = try_get(self.api(i) + "/v1/supply")
        if not s:
            return False, "no answer"
        total = s["pool"] + s["unpaid_credits"] + s["utxo_total"]
        ok = s["issued"] == total and s["issued"] == issued_through(s["height"])
        return ok, (f"height {s['height']}: issued {s['issued']} = pool {s['pool']} + unpaid "
                    f"{s['unpaid_credits']} + utxo {s['utxo_total']}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default="target/release")
    ap.add_argument("--work", default=".local/devnet/smoke")
    ap.add_argument("--base-port", type=int, default=42400)
    ap.add_argument("--threads", type=int, default=2)
    ap.add_argument("--blocks", type=int, default=30)
    a = ap.parse_args()

    bin_dir = (REPO / a.bin).resolve()
    work = (REPO / a.work).resolve()
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)

    # A payout address that no key controls: devnet test coins only.
    commitment = hashlib.sha3_256(b"QUBIQOIN devnet smoke test payout (no key)").digest()
    address = encode_address("dqbq", commitment)

    net = Net(bin_dir, work, a.base_port)
    miner: Proc | None = None
    exit_codes: dict[str, int | None] = {}
    try:
        net.start_node(0, [])
        net.start_node(1, [0])
        net.start_node(2, [0, 1])
        inf = net.info(0)
        net.check("three nodes answer on devnet", bool(inf) and inf.get("network") == "devnet",
                  f"chain_id {inf.get('chain_id') if inf else None}")
        genesis = {net.info(i)["genesis"] for i in range(3)}
        net.check("identical genesis hash", len(genesis) == 1, next(iter(genesis))[:16])

        exe = bin_dir / ("qubiqoin-miner.exe" if os.name == "nt" else "qubiqoin-miner")
        t0 = time.time()
        miner = Proc("miner", [str(exe), "--node", net.api(0), "--address", address,
                               "--backend", "cpu", "--threads", str(a.threads),
                               "--json", "--stdin-control"], work / "miner.log")
        ok = net.wait_height(0, 1, 120)
        net.check("first block mined by the real miner", ok, f"{time.time() - t0:.1f} s after miner start")

        ok = net.wait_height(0, a.blocks, 900)
        net.check(f"{a.blocks} blocks produced", ok, f"{time.time() - t0:.0f} s")
        ok, d = net.wait_agree([0, 1, 2], 30)
        net.check("three nodes agree on the tip", ok, d)
        for i in range(3):
            ok, d = net.supply_ok(i)
            net.check(f"supply invariant on node{i}", ok, d)

        h = net.info(0)["height"]
        paid = 0
        for height in range(1, h + 1):
            b = try_get(net.api(0) + f"/v1/block/{height}")
            if b:
                paid += len(b.get("payouts", []))
        net.check("payouts were made", paid > 0, f"{paid} payouts in {h} blocks")
        m = try_get(net.api(0) + f"/v1/miner/{address}")
        net.check("miner account is visible", m is not None, json.dumps(m)[:160] if m else "")

        # Restart catch-up.
        exit_codes["node2 (first stop)"] = net.nodes[2].stop()
        target = net.info(0)["height"] + 8
        net.wait_height(0, target, 600)
        t1 = time.time()
        net.start_node(2, [0, 1])
        ok, d = net.wait_agree([0, 1, 2], 60)
        net.check("restarted node catches up", ok, f"{d} in {time.time() - t1:.1f} s")

        # Loss of the node everyone was pointed at.
        miner_code = miner.stop()
        exit_codes["miner (first)"] = miner_code
        exit_codes["node0"] = net.nodes[0].stop()
        miner = Proc("miner", [str(exe), "--node", net.api(1), "--address", address,
                               "--backend", "cpu", "--threads", str(a.threads),
                               "--json", "--stdin-control"], work / "miner2.log")
        target = net.info(1)["height"] + 6
        ok = net.wait_height(1, target, 600)
        net.check("mining continues without the first node", ok, f"node1 at {net.info(1)['height']}")
        ok, d = net.wait_agree([1, 2], 30)
        net.check("survivors agree", ok, d)
        t2 = time.time()
        net.start_node(3, [2])  # a new node that knows only one survivor
        ok, d = net.wait_agree([1, 2, 3], 120)
        net.check("a new node syncs from a survivor alone", ok, f"{d} in {time.time() - t2:.1f} s")
        for i in (1, 2, 3):
            ok, d = net.supply_ok(i)
            net.check(f"supply invariant on node{i} after churn", ok, d)
        peers = try_get(net.api(1) + "/v1/peers")
        body = json.dumps(peers) if peers is not None else ""
        net.check("/v1/peers carries no address", "127.0.0.1" not in body and peers is not None,
                  f"{len(peers) if isinstance(peers, list) else '?'} entries")
    except Exception as e:  # noqa: BLE001
        net.check("run completed without an exception", False, repr(e))
    finally:
        if miner is not None:
            exit_codes["miner (last)"] = miner.stop()
        for i, n in sorted(net.nodes.items()):
            if n.p.poll() is None:
                exit_codes[f"node{i}"] = n.stop()

    clean = all(c == 0 for c in exit_codes.values())
    net.check("every process stopped cleanly on `stop`", clean,
              ", ".join(f"{k}={v}" for k, v in exit_codes.items()))
    books = [i for i in net.nodes if any((work / f"node{i}").glob("peer*"))]
    net.check("peer book written on shutdown", len(books) > 0, f"nodes with a peer book: {books}")

    failed = [r for r in net.results if not r[1]]
    print(f"\n{len(net.results) - len(failed)} passed, {len(failed)} failed")
    (work / "result.json").write_text(json.dumps(
        [{"check": n, "pass": ok, "detail": d} for n, ok, d in net.results], indent=2))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
