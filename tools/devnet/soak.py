#!/usr/bin/env python3
"""Soak test: a six-node devnet in Linux containers for hours, through
changes of hashrate, a partition, hard kills, a wiped node, continuous
transactions and continuous use of a public API, with invariants checked
every minute.

Topology (everything named qbq-soak-x-*; two internal Docker networks):

    net A: node1  node2  node3  node4
    net B:               node3  node4  node5  node6

  node1  hosts miner1 (weak: --miner1-cpus of a CPU) whose rewards go to
         the customer wallet cust-a of the transaction generator
  node2  hosts qbq-soak-x-walletd: qubiqoin-walletd over an exchange's hot
         wallet, two command-line wallets, and tools/devnet/soak/txgen.py
         (deposits, withdrawals to addresses and to a Q-ID name, the
         exchange simulator's books checked against getbalance)
  node3, node4  on both networks; node4 hosts the strong miner of phase 2
  node5  --public-api with its API on the network; qbq-soak-x-apiclient
         (tools/devnet/soak/apiclient.py) uses it all the time from net B
  node6  hosts miner2 (--miner2-cpus, about twice miner1)

Phases (durations scale with --scale):

  ramp       the strong miner lifts the difficulty from devnet's initial 200
             to what the two miners justify, then the chain settles
  steady-1   two miners of different strength
  partition  node3 and node4 leave net B: node5 and node6 alone, mining
             on both sides for 20 minutes, then they return (miners keep
             running); every node must end on the heavier chain
  kills      SIGKILL and restart of nodes, the one with the most peers
             first, the walletd's and a miner's host among them, one kill
             during start-up
  resync-1   a node's volume is deleted; it syncs from scratch
  steady-2   baseline for phase 2
  10x        a miner with ten times the others' hashrate for 30 minutes
  recovery   until the difficulty is within 20 % of the baseline (rule A,
             decision 0004), with kills, a burst test of the public API
             and a second resync on the way
  final      steady, then miners stop, all must agree, clean stop

Every --sample seconds: tip, height, peers, synced, difficulty of every
node; agreement on the block at the common height minus two (within each
side while partitioned); total work of the tip once all tips are equal;
the supply invariant (issued = pool + unpaid + utxo, and issued = 5 QBQ x
height) on every node; local_bans; docker stats; size of each data
directory; WARN/ERROR lines of every container, counted and classified;
the transaction generator's and the API client's reports. Samples go to
<out>/samples.jsonl, phase results to <out>/events.jsonl, invariant
violations to <out>/violations.jsonl (with API snapshots and log tails
under <out>/violations/), container logs to <out>/logs/, the final main
chain to <out>/chain.jsonl and the totals to <out>/summary.json.

    python tools/devnet/soak.py run --out .local/soak/x
    python tools/devnet/soak.py run --out .local/soak-test --scale 0.05 --sample 20
    python tools/devnet/soak.py cleanup

The driver can run on the host or in the tools image (with the Docker
socket mounted), so that it does not depend on the session that started
it. Standard library only. Creates and removes only qbq-soak-x-* resources
(another run on the same host used qbq-soak-* and qbq-soakte-* names).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import random
import re
import statistics
import sys
import threading
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import docker_net as dn  # noqa: E402  (run, docker, api, inspect, parse_ns, HARDEN, issued_through)

P = "qbq-soak-x"
NET_A, NET_B = f"{P}-net-a", f"{P}-net-b"
IDS = [1, 2, 3, 4, 5, 6]
NETS = {1: [NET_A], 2: [NET_A], 3: [NET_A, NET_B], 4: [NET_A, NET_B], 5: [NET_B], 6: [NET_B]}
PEERS = {1: ["node2"], 2: ["node1"], 3: ["node1", "node2"], 4: ["node1", "node3"],
         5: ["node3", "node4"], 6: ["node4", "node5"]}
PUBLIC = 5
SIDES = ([1, 2, 3, 4], [5, 6])  # while partitioned
MINER1, MINER2, BIG = f"{P}-miner1", f"{P}-miner2", f"{P}-miner-big"
MINER_HOST = {MINER1: 1, MINER2: 6, BIG: 4}
WALLETD, WALLETD_HOST, WALLETD_VOL = f"{P}-walletd", 2, f"{P}-walletd"
APICLIENT, APIBURST, EXSIM = f"{P}-apiclient", f"{P}-apiburst", f"{P}-exsim"
KEYLESS = dn.encode_address("dqbq", dn.hashlib.sha3_256(b"QUBIQOIN soak miner 2 (no key)").digest())
KEYLESS_BIG = dn.encode_address("dqbq", dn.hashlib.sha3_256(b"QUBIQOIN soak strong miner (no key)").digest())
TARGET = 60.0
LEVEL = re.compile(r"\s(WARN|ERROR)\s")


def node(i: int) -> str:
    return f"{P}-node{i}"


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def mem_bytes(text: str) -> int | None:
    m = re.match(r"\s*([\d.]+)\s*([KMGT]?i?B)", text)
    if not m:
        return None
    mult = {"B": 1, "KiB": 1024, "MiB": 1024 ** 2, "GiB": 1024 ** 3, "TiB": 1024 ** 4,
            "kB": 1000, "KB": 1000, "MB": 1000 ** 2, "GB": 1000 ** 3}.get(m.group(2), 1)
    return int(float(m.group(1)) * mult)


def classify(line: str) -> str:
    """A WARN/ERROR line without its time stamps, numbers, hashes and addresses."""
    m = LEVEL.search(line)
    text = line[m.start():].strip() if m else line
    text = re.sub(r"[0-9a-f]{12,}", "<hex>", text)
    text = re.sub(r"\b\d{1,3}(\.\d{1,3}){3}(:\d+)?\b", "<addr>", text)
    text = re.sub(r"\d+(\.\d+)?", "<n>", text)
    return text[:200]


class Soak:
    def __init__(self, a):
        self.a = a
        self.out: Path = a.out
        (self.out / "logs").mkdir(parents=True, exist_ok=True)
        (self.out / "violations").mkdir(exist_ok=True)
        self.lock = threading.Lock()
        self.vlock = threading.RLock()
        self.pool = concurrent.futures.ThreadPoolExecutor(max_workers=10)
        self.t0 = time.time()
        self.phase = "setup"
        self.partitioned = False
        self.down: set[int] = set()            # nodes taken down on purpose
        self.grace: dict[int, float] = {}      # node -> until when it is not judged
        self.side_grace_until = 0.0            # after a cut or a heal
        self.helper_down: dict[str, float] = {}  # helper container -> until when its outage is expected
        self.down_windows: list[tuple[float, float, int]] = []  # (start, end, node)
        self.log_seen: dict[str, int] = {}
        self.warn: dict[str, dict[str, int]] = {}  # container -> class -> count
        self.special: dict[str, list[str]] = {}    # container -> notable lines
        self.active_violations: dict[str, dict] = {}
        self.violation_count = 0
        self.diverged_streak: dict[str, int] = {}
        self.unresponsive: dict[int, int] = {}
        self.hashrates: dict[str, float] = {}
        self.txgen_last: dict = {}
        self.txgen_events: dict[str, int] = {}
        self.api_last: dict = {}
        self.api_totals = {"reports": 0, "requests": 0, "429": 0, "5xx": 0, "no_answer": 0,
                           "no_answer_expected": 0, "unexpected": 0}
        self.results: dict[str, object] = {}
        self.stop_sampler = threading.Event()
        self.miner_address = None
        self.rng = random.Random(a.seed)
        self.samples = 0
        self.started_helpers: set[str] = set()

    # ------------------------------------------------------------- output --

    def write(self, name: str, obj: dict) -> None:
        with self.lock:
            with open(self.out / name, "a", encoding="utf-8") as f:
                f.write(json.dumps(obj, default=str, sort_keys=True) + "\n")

    def event(self, kind: str, **data) -> None:
        rec = {"t": now_iso(), "elapsed": round(time.time() - self.t0, 1), "phase": self.phase,
               "event": kind, **data}
        self.write("events.jsonl", rec)
        short = json.dumps(data, default=str)
        print(f"[{rec['elapsed']:8.0f}s] {self.phase:10} {kind}: {short[:600]}", flush=True)

    def scaled(self, seconds: float) -> float:
        return max(10.0, seconds * self.a.scale)

    def sleep(self, seconds: float) -> None:
        end = time.time() + seconds
        while time.time() < end:
            time.sleep(min(5.0, max(0.0, end - time.time())))

    # ------------------------------------------------------------- docker --

    def api(self, i: int, path: str):
        return dn.api(node(i), path)

    def multi(self, i: int, paths: list[str], disk: bool = False) -> dict[str, object]:
        """Several GETs (and the size of the data directory) in one `docker exec`:
        under load each exec costs seconds."""
        script = "".join(f'echo "@@@ {p}"; qubiqoin-healthcheck --print "{p}" || echo null; ' for p in paths)
        if disk:
            script += ('echo "@@@ disk"; du -sb /var/lib/qubiqoin | cut -f1; '
                       'stat -c %s /var/lib/qubiqoin/chain.redb 2>/dev/null || true')
        try:
            p = dn.docker("exec", node(i), "sh", "-c", script, timeout=90)
        except dn.subprocess.TimeoutExpired:
            return {}
        if p.returncode != 0 and "@@@" not in p.stdout:
            return {}
        out: dict[str, object] = {}
        for part in p.stdout.split("@@@ ")[1:]:
            key, _, body = part.partition("\n")
            body = body.strip()
            if key == "disk":
                nums = [int(x) for x in body.split() if x.isdigit()]
                out["disk"] = {"data_dir": nums[0], "chain_redb": nums[1] if len(nums) > 1 else None} if nums else None
                continue
            try:
                out[key] = json.loads(body) if body and body != "null" else None
            except ValueError:
                out[key] = None
        return out

    def infos(self, ids) -> dict[int, dict | None]:
        futs = {i: self.pool.submit(self.api, i, "/v1/info") for i in ids}
        return {i: f.result() for i, f in futs.items()}

    def header(self, i: int, ident):
        return self.api(i, f"/v1/header/{ident}")

    def run_node(self, i: int) -> None:
        args = ["run", "-d", "--name", node(i), "--hostname", f"node{i}", "--network", NETS[i][0],
                "--network-alias", f"node{i}", "--cpus", str(self.a.node_cpus), "--memory", "1g",
                "--memory-swap", "1g", "--pids-limit", "512", *dn.HARDEN, "--label", "qbq-soak=1",
                "-v", f"{node(i)}:/var/lib/qubiqoin", self.a.image,
                "--network", "devnet", "--no-seeds", "--allow-private-peers"]
        for p in PEERS[i]:
            args += ["--peer", f"{p}:42333"]
        if i == PUBLIC:
            args += ["--rpc", "0.0.0.0:42334", "--public-api"]
        dn.docker(*args, check=True)
        for net in NETS[i][1:]:
            dn.docker("network", "connect", "--alias", f"node{i}", net, node(i), check=True)

    def run_miner(self, name: str, address: str, cpus: float, threads: int) -> None:
        dn.docker("rm", "-f", "-v", name)
        dn.docker("run", "-d", "--name", name, "--network", f"container:{node(MINER_HOST[name])}", "--init",
                  "--no-healthcheck", "--cpus", str(cpus), "--memory", "256m", "--memory-swap", "256m",
                  *dn.HARDEN, "--label", "qbq-soak=1", "--entrypoint", "qubiqoin-miner", self.a.image,
                  "--node", "http://127.0.0.1:42334", "--address", address, "--backend", "cpu",
                  "--threads", str(threads), "--json", check=True)

    def run_walletd(self) -> None:
        dn.docker("rm", "-f", WALLETD)
        dn.docker("run", "-d", "--name", WALLETD, "--network", f"container:{node(WALLETD_HOST)}", "--init",
                  "--no-healthcheck", "--cpus", str(self.a.walletd_cpus), "--memory", "1g", "--memory-swap", "1g",
                  *dn.HARDEN, "--tmpfs", "/tmp", "--label", "qbq-soak=1", "-v", f"{WALLETD_VOL}:/work",
                  "--stop-timeout", "40", self.a.tools_image,
                  "python3", "/opt/qubiqoin/tools/devnet/soak/txgen.py", "run",
                  "--cycle", str(self.a.tx_cycle), check=True)

    def run_apiclient(self) -> None:
        dn.docker("rm", "-f", APICLIENT)
        dn.docker("run", "-d", "--name", APICLIENT, "--network", NET_B, "--init", "--no-healthcheck",
                  "--cpus", "0.2", "--memory", "128m", "--memory-swap", "128m", *dn.HARDEN,
                  "--label", "qbq-soak=1", self.a.tools_image,
                  "python3", "/opt/qubiqoin/tools/devnet/soak/apiclient.py", "normal",
                  "--url", f"http://node{PUBLIC}:42334", "--rate", str(self.a.api_rate),
                  "--report", str(self.a.sample), check=True)

    def restart_dependents(self, i: int) -> list[str]:
        """Containers in node i's network namespace lose their network when
        it restarts; they are restarted after it."""
        done = []
        for name, host in MINER_HOST.items():
            if host == i and dn.inspect(name, "{{.State.Status}}") == "running":
                dn.docker("restart", "-t", "5", name)
                done.append(name)
        if i == WALLETD_HOST and dn.inspect(WALLETD, "{{.State.Status}}") in ("running", "exited"):
            self.helper_down[WALLETD] = time.time() + 180
            dn.docker("restart", "-t", "40", WALLETD, timeout=120)
            done.append(WALLETD)
        return done

    def save_logs(self, name: str) -> None:
        """Appends what is new in a container's log to <out>/logs/<name>.log."""
        since = self.log_seen.get(name)
        args = ["logs", "--timestamps"]
        if since:
            args += ["--since", str(since // 1_000_000_000 - 1)]
        p = dn.docker(*args, name, timeout=300)
        if p.returncode != 0:
            return
        new = []
        last = since or 0
        for ln in (p.stdout + p.stderr).splitlines():
            ts = dn.parse_ns(ln.split(" ", 1)[0])
            if ts is None or (since and ts <= since):
                continue
            last = max(last, ts)
            new.append(ln)
        if not new:
            return
        self.log_seen[name] = last
        with self.lock:
            with open(self.out / "logs" / f"{name}.log", "a", encoding="utf-8") as f:
                f.write("\n".join(new) + "\n")
        with self.vlock:
            self.digest_logs(name, new)

    def digest_logs(self, name: str, lines: list[str]) -> None:
        w = self.warn.setdefault(name, {})
        sp = self.special.setdefault(name, [])
        for ln in lines:
            body = ln.split(" ", 1)[1] if " " in ln else ln
            if body.startswith("txgen "):
                self.digest_txgen(body[6:])
                continue
            if body.startswith("apiclient "):
                self.digest_api(body[10:])
                continue
            if body.startswith("{") and '"event":"hashrate"' in body.replace(" ", ""):
                try:
                    self.hashrates[name] = float(json.loads(body)["hashrate_hs"])
                except (ValueError, KeyError):
                    pass
            if LEVEL.search(ln):
                c = classify(ln)
                w[c] = w.get(c, 0) + 1
            if "panicked" in ln:
                self.violation(f"panic:{name}", f"a panic in the log of {name}", {"line": ln[:400]})
            if "locally banned peer" in ln:
                self.violation(f"ban-log:{name}", f"{name} banned a peer", {"line": ln[:400]})
            for key in ("reorganized chain", "locally banned peer", "chain loaded", "chain database:",
                        "peers see this node", "starting, data in"):
                if key in ln:
                    sp.append(ln[:300])
                    break
        if len(sp) > 4000:
            del sp[:-4000]

    def digest_txgen(self, text: str) -> None:
        try:
            ev = json.loads(text)
        except ValueError:
            return
        kind = ev.get("event", "?")
        self.txgen_events[kind] = self.txgen_events.get(kind, 0) + 1
        if kind == "status":
            self.txgen_last = ev
            if (ev.get("ledger") or {}).get("ok"):
                self.clear_violation("ledger")
        elif kind == "ledger_mismatch":
            self.violation("ledger", "the exchange's books differ from walletd getbalance", ev)
        elif kind == "name_payment_wrong_address":
            self.violation("name-address", "a payment to the name went to another address", ev)
        elif kind == "receipts" and ev.get("missing"):
            self.violation("receipts", "cust-b lacks confirmed withdrawals", ev)
        elif kind == "error":
            self.write("txgen_errors.jsonl", ev)

    def digest_api(self, text: str) -> None:
        try:
            ev = json.loads(text)
        except ValueError:
            return
        if ev.get("event") == "burst":
            self.event("api-burst", **ev)
            return
        if ev.get("event") != "report":
            return
        self.api_last = ev
        tot = ev.get("totals", {})
        t_end = ev.get("t", time.time())
        t_start = t_end - ev.get("seconds", 60)
        expected = any(s <= t_end + 5 and e >= t_start - 5 for s, e, i in self.down_windows if i == PUBLIC) \
            or self.down_now(PUBLIC)
        self.api_totals["reports"] += 1
        for k in ("requests", "429", "5xx"):
            self.api_totals[k] += tot.get(k, 0)
        key = "no_answer_expected" if expected else "no_answer"
        self.api_totals[key] += tot.get("no_answer", 0)
        self.api_totals["unexpected"] += len(ev.get("unexpected", []))
        if tot.get("429"):
            self.violation("api-429", "normal use of the public API was rate limited", ev)
        if tot.get("5xx") or (tot.get("no_answer") and not expected):
            self.violation("api-errors", "the public API failed normal requests", ev)
        pm = ev.get("public_mode", {})
        if pm and not all(pm.values()) and not expected:
            self.violation("api-public-mode", "a --public-api rule did not hold", ev)

    def down_now(self, i: int) -> bool:
        return i in self.down

    # --------------------------------------------------------- violations --

    def violation(self, key: str, what: str, detail) -> None:
        """Records the start of a violation (once per episode) with a snapshot."""
        with self.vlock:
            self._violation(key, what, detail)

    def _violation(self, key: str, what: str, detail) -> None:
        if key in self.active_violations:
            self.active_violations[key]["seen"] += 1
            self.active_violations[key]["last"] = now_iso()
            return
        self.violation_count += 1
        rec = {"t": now_iso(), "elapsed": round(time.time() - self.t0, 1), "phase": self.phase,
               "key": key, "what": what, "detail": detail, "seen": 1, "last": now_iso()}
        self.active_violations[key] = rec
        self.write("violations.jsonl", rec)
        print(f"[VIOLATION] {key}: {what}: {json.dumps(detail, default=str)[:500]}", flush=True)
        try:
            self.snapshot(f"{int(time.time())}-{re.sub(r'[^a-z0-9-]', '_', key)}")
        except Exception as e:  # noqa: BLE001
            print(f"snapshot failed: {e!r}", flush=True)

    def clear_violation(self, key: str) -> None:
        rec = self.active_violations.pop(key, None)
        if rec:
            self.write("violations.jsonl", {"t": now_iso(), "key": key, "cleared": True,
                                            "started": rec["t"], "samples_seen": rec["seen"]})

    def snapshot(self, tag: str) -> None:
        d = self.out / "violations" / tag
        d.mkdir(parents=True, exist_ok=True)
        snap = {}
        for i in IDS:
            snap[f"node{i}"] = {p: self.api(i, p) for p in ("/v1/info", "/v1/supply", "/v1/node/self", "/v1/peers")}
        (d / "api.json").write_text(json.dumps(snap, indent=1, default=str), encoding="utf-8")
        for name in [node(i) for i in IDS] + [WALLETD, APICLIENT, MINER1, MINER2]:
            p = dn.docker("logs", "--timestamps", "--tail", "300", name, timeout=120)
            (d / f"{name}.tail.log").write_text(p.stdout + p.stderr, encoding="utf-8")

    # ------------------------------------------------------------ sampling --

    def stats(self) -> dict[str, dict]:
        mine = dn.docker("ps", "--filter", f"name=^{P}-", "--format", "{{.Names}}", timeout=60).stdout.split()
        if not mine:
            return {}
        p = dn.docker("stats", "--no-stream", "--format", "{{.Name}}\t{{.MemUsage}}\t{{.CPUPerc}}", *mine,
                      timeout=120)
        out = {}
        for ln in p.stdout.splitlines():
            parts = ln.split("\t")
            if len(parts) == 3 and parts[0].startswith(P):
                out[parts[0]] = {"mem": mem_bytes(parts[1].split("/")[0]),
                                 "cpu": float(parts[2].rstrip("%") or 0)}
        return out

    def disk(self, i: int) -> dict | None:
        p = dn.docker("exec", node(i), "sh", "-c",
                      "du -sb /var/lib/qubiqoin | cut -f1; stat -c %s /var/lib/qubiqoin/chain.redb", timeout=60)
        nums = [int(x) for x in p.stdout.split() if x.isdigit()]
        return {"data_dir": nums[0], "chain_redb": nums[1] if len(nums) > 1 else None} if nums else None

    def node_sample(self, i: int) -> dict:
        paths = ["/v1/info", "/v1/supply"] + ([] if i == PUBLIC else ["/v1/node/self"])
        r = self.multi(i, paths, disk=True)
        info = r.get("/v1/info")
        s = {"info": None}
        if not isinstance(info, dict):
            return s
        s["info"] = {k: info.get(k) for k in ("height", "tip", "peers", "synced", "best_peer_height",
                                               "difficulty", "block_time_avg", "mempool", "hashrate")}
        sup = r.get("/v1/supply")
        if isinstance(sup, dict):
            total = sup["pool"] + sup["unpaid_credits"] + sup["utxo_total"]
            s["supply"] = {"height": sup["height"], "issued": sup["issued"], "pool": sup["pool"],
                           "unpaid": sup["unpaid_credits"], "utxo": sup["utxo_total"],
                           "ok": sup["issued"] == total and sup["issued"] == dn.issued_through(sup["height"])}
        me = r.get("/v1/node/self")
        if isinstance(me, dict):
            s["self"] = {k: me.get(k) for k in ("local_bans", "state", "outbound", "inbound",
                                                "partition_suspected_since", "uptime")}
        s["disk"] = r.get("disk")
        return s

    def groups(self) -> list[list[int]]:
        return [list(g) for g in SIDES] if self.partitioned else [list(IDS)]

    def sample(self) -> None:
        t = time.time()
        states_raw = dn.docker("inspect", "-f", "{{.Name}} {{.State.Status}} {{.State.ExitCode}} {{.State.OOMKilled}}",
                               *[node(i) for i in IDS], MINER1, MINER2, WALLETD, APICLIENT, timeout=60).stdout
        states = {}
        for ln in states_raw.splitlines():
            parts = ln.strip().lstrip("/").split()
            if len(parts) >= 4:
                states[parts[0]] = {"status": parts[1], "exit": parts[2], "oom": parts[3]}
        stats_fut = self.pool.submit(self.stats)
        futs = {i: self.pool.submit(self.node_sample, i) for i in IDS}
        nodes = {i: f.result() for i, f in futs.items()}
        st = stats_fut.result()
        rec = {"t": now_iso(), "elapsed": round(t - self.t0, 1), "phase": self.phase,
               "partitioned": self.partitioned, "down": sorted(self.down), "nodes": {}, "agreement": [],
               "containers": states, "stats": st}
        for i in IDS:
            n = nodes[i]
            n["state"] = states.get(node(i), {}).get("status")
            rec["nodes"][f"node{i}"] = n
            in_grace = self.grace.get(i, 0) > t or i in self.down
            # A node that should run and does not. The states were read at the start of the
            # sample, possibly while a phase had the node down on purpose: look again.
            if i not in self.down and n["state"] != "running" and \
                    dn.inspect(node(i), "{{.State.Status}}") != "running" and i not in self.down:
                self.violation(f"node-down:{i}", f"node{i} is not running", states.get(node(i)))
            elif i not in self.down:
                self.clear_violation(f"node-down:{i}")
            if n["info"] is None and n["state"] == "running" and not in_grace:
                self.unresponsive[i] = self.unresponsive.get(i, 0) + 1
                if self.unresponsive[i] >= 3:
                    self.violation(f"api:{i}", f"node{i} runs but its API did not answer 3 samples in a row", n)
            else:
                self.unresponsive[i] = 0
                self.clear_violation(f"api:{i}")
            sup = n.get("supply")
            if sup and not sup["ok"]:
                self.violation(f"supply:{i}", f"supply invariant broken on node{i}", sup)
            elif sup:
                self.clear_violation(f"supply:{i}")
            bans = (n.get("self") or {}).get("local_bans")
            if bans:
                self.violation(f"bans:{i}", f"node{i} reports local_bans {bans}", n.get("self"))
        # Agreement on the block two below the lowest height, per group.
        for g in self.groups():
            live = [i for i in g if nodes[i]["info"] and self.grace.get(i, 0) <= t and i not in self.down]
            if len(live) < 2:
                continue
            hmin = min(nodes[i]["info"]["height"] for i in live)
            h = hmin - 2
            if h < 1:
                continue
            tips = {nodes[i]["info"]["tip"] for i in live}
            tip = next(iter(tips)) if len(tips) == 1 else None
            paths = [f"/v1/header/{h}"] + ([f"/v1/header/{tip}"] if tip else [])
            heads = {i: f.result() for i, f in {i: self.pool.submit(self.multi, i, paths) for i in live}.items()}
            hashes = {i: (heads[i].get(paths[0]) or {}).get("hash") for i in live}
            agree = len(set(hashes.values())) == 1 and None not in hashes.values()
            entry = {"group": g, "live": live, "height": h, "agree": agree,
                     "heights": {i: nodes[i]["info"]["height"] for i in live}, "tips_equal": len(tips) == 1}
            if tip:
                works = {i: (heads[i].get(paths[1]) or {}).get("work") for i in live}
                read = {w for w in works.values() if w is not None}
                entry["tip_work"] = sorted(read)
                entry["tip_work_unread"] = [i for i, w in works.items() if w is None]
                entry["work_agree"] = len(read) <= 1
                if not entry["work_agree"]:
                    self.violation("work", "nodes on the same tip report different total work", entry)
            gk = "-".join(map(str, g))
            if agree or t < self.side_grace_until:
                self.diverged_streak[gk] = 0
                if agree:
                    self.clear_violation(f"diverged:{gk}")
            else:
                self.diverged_streak[gk] = self.diverged_streak.get(gk, 0) + 1
                entry["hashes"] = hashes
                if self.diverged_streak[gk] >= self.a.diverge_samples:
                    self.violation(f"diverged:{gk}", f"nodes {live} disagree on block {h} for "
                                   f"{self.diverged_streak[gk]} samples", entry)
            rec["agreement"].append(entry)
        # Helpers that must keep running.
        for name in (WALLETD, APICLIENT, MINER1, MINER2):
            s = states.get(name, {}).get("status")
            if s and s != "running" and self.helper_down.get(name, 0) < t and name in self.started_helpers:
                self.violation(f"helper:{name}", f"{name} is {s}", states.get(name))
        def logs(name: str) -> None:
            try:
                self.save_logs(name)
            except Exception as e:  # noqa: BLE001
                print(f"logs of {name}: {e!r}", flush=True)

        names = [n for n in [node(i) for i in IDS] + [MINER1, MINER2, BIG, WALLETD, APICLIENT, EXSIM]
                 if n in states or n in (BIG, EXSIM)]
        list(self.pool.map(logs, names))
        rec["warn_error_totals"] = {k: sum(v.values()) for k, v in self.warn.items()}
        rec["hashrates"] = dict(self.hashrates)
        rec["txgen"] = self.txgen_last
        rec["api"] = {"last": {k: self.api_last.get(k) for k in ("totals", "p50_ms", "p95_ms", "max_ms",
                                                                  "public_mode", "unexpected")},
                      "totals": dict(self.api_totals)}
        rec["violations_total"] = self.violation_count
        rec["violations_active"] = sorted(self.active_violations)
        rec["sample_seconds"] = round(time.time() - t, 1)
        self.write("samples.jsonl", rec)
        self.samples += 1
        hs = ", ".join(f"n{i}@{(nodes[i]['info'] or {}).get('height', '-')}/"
                       f"{(nodes[i]['info'] or {}).get('peers', '-')}" for i in IDS)
        print(f"[{rec['elapsed']:8.0f}s] {self.phase:10} sample {self.samples}: {hs}; "
              f"agree={[e['agree'] for e in rec['agreement']]}; violations={self.violation_count} "
              f"active={rec['violations_active']}; txgen cycle {self.txgen_last.get('cycle')}", flush=True)

    def sampler(self) -> None:
        while not self.stop_sampler.is_set():
            t = time.time()
            try:
                self.sample()
            except Exception:  # noqa: BLE001
                print("sampler error:\n" + traceback.format_exc(), flush=True)
            self.stop_sampler.wait(max(1.0, self.a.sample - (time.time() - t)))

    # ------------------------------------------------------------ helpers --

    def reference(self, exclude=()) -> tuple[int, dict] | None:
        ids = [i for i in IDS if i not in exclude and i not in self.down]
        infos = {i: x for i, x in self.infos(ids).items() if x}
        if not infos:
            return None
        i = max(infos, key=lambda k: infos[k]["height"])
        return i, infos[i]

    def wait_caught_up(self, i: int, timeout: float) -> tuple[bool, float, dict]:
        """Until node i is on the chain of the highest other node at that one's height."""
        t0 = time.time()
        last = {}
        while time.time() - t0 < timeout:
            ref = self.reference(exclude=[i])
            x = self.api(i, "/v1/info")
            if ref and x:
                ri, rx = ref
                last = {"node": x["height"], "ref": f"node{ri}@{rx['height']}"}
                if x["tip"] == rx["tip"]:
                    return True, time.time() - t0, last
                if x["height"] >= rx["height"]:
                    h = self.header(i, rx["height"])
                    if h and h["hash"] == rx["tip"]:
                        return True, time.time() - t0, last
            time.sleep(1.0)
        return False, time.time() - t0, last

    def wait_all_agree(self, timeout: float, ids=IDS) -> tuple[bool, float, str]:
        t0 = time.time()
        last = ""
        while time.time() - t0 < timeout:
            infos = self.infos([i for i in ids if i not in self.down])
            if all(infos.values()):
                tips = {x["tip"] for x in infos.values()}
                last = ", ".join(f"node{i}@{x['height']}" for i, x in infos.items())
                if len(tips) == 1:
                    return True, time.time() - t0, last
            time.sleep(1.0)
        return False, time.time() - t0, last

    def logs_since(self, name: str, since: str) -> list[str]:
        p = dn.docker("logs", "--since", since, name, timeout=300)
        return (p.stdout + p.stderr).splitlines()

    def chain_difficulty(self, i: int, n: int) -> tuple[list[int], list[int]]:
        """Difficulties and block intervals of the last n blocks on node i."""
        x = self.api(i, "/v1/info")
        if not x:
            return [], []
        top = x["height"]
        hs = [self.pool.submit(self.header, i, h) for h in range(max(1, top - n), top + 1)]
        heads = [f.result() for f in hs]
        heads = [h for h in heads if h]
        diffs = [int(h["difficulty"]) for h in heads]
        times = [int(h.get("timestamp", h.get("time", 0))) for h in heads]
        gaps = [b - a for a, b in zip(times, times[1:])]
        return diffs, gaps

    # -------------------------------------------------------------- setup --

    def cleanup(self) -> None:
        p = dn.docker("ps", "-a", "--filter", f"name=^{P}-", "--format", "{{.Names}}")
        names = [n for n in p.stdout.split() if n.startswith(P + "-") and n != f"{P}-driver"]
        if names:
            dn.docker("rm", "-f", "-v", *names, timeout=300)
        for net in (NET_A, NET_B):
            dn.docker("network", "rm", net)
        p = dn.docker("volume", "ls", "--format", "{{.Name}}")
        vols = [v for v in p.stdout.split() if v.startswith(P + "-")]
        if vols:
            dn.docker("volume", "rm", *vols, timeout=300)

    def setup(self) -> None:
        a = self.a
        self.cleanup()
        for net in (NET_A, NET_B):
            dn.docker("network", "create", "--internal", "--label", "qbq-soak=1", net, check=True)
        for i in IDS:
            dn.docker("volume", "create", "--label", "qbq-soak=1", node(i), check=True)
        dn.docker("volume", "create", "--label", "qbq-soak=1", WALLETD_VOL, check=True)
        p = dn.docker("run", "--rm", "--network", "none", "-v", f"{WALLETD_VOL}:/work", a.tools_image,
                      "python3", "/opt/qubiqoin/tools/devnet/soak/txgen.py", "init", timeout=600, check=True)
        self.miner_address = json.loads(p.stdout.strip().splitlines()[-1])["miner_address"]
        for i in IDS:
            self.run_node(i)
        for i in IDS:
            t0 = time.time()
            while self.api(i, "/v1/info") is None:
                if time.time() - t0 > 90:
                    raise RuntimeError(f"node{i} did not answer")
                time.sleep(0.5)
        infos = self.infos(IDS)
        genesis = {x["genesis"] for x in infos.values()}
        image_id = dn.docker("image", "inspect", "-f", "{{.Id}}", a.image).stdout.strip()
        tools_id = dn.docker("image", "inspect", "-f", "{{.Id}}", a.tools_image).stdout.strip()
        revision = dn.docker("image", "inspect", "-f",
                             '{{index .Config.Labels "org.opencontainers.image.revision"}}', a.image).stdout.strip()
        users = {dn.inspect(node(i), "{{.Config.User}}") for i in IDS}
        internal = {net: dn.docker("network", "inspect", "-f", "{{.Internal}}", net).stdout.strip()
                    for net in (NET_A, NET_B)}
        self.results["setup"] = {"image": a.image, "image_id": image_id, "tools_image_id": tools_id,
                                 "revision_label": revision, "genesis": sorted(genesis),
                                 "version": infos[1].get("version"), "chain_id": infos[1].get("chain_id"),
                                 "users": sorted(users), "internal": internal,
                                 "miner1_address": self.miner_address, "miner2_address": KEYLESS,
                                 "big_address": KEYLESS_BIG}
        self.event("setup", **self.results["setup"])
        if len(genesis) != 1:
            self.violation("genesis", "nodes report different genesis blocks", sorted(genesis))
        self.run_miner(MINER1, self.miner_address, a.miner1_cpus, 1)
        self.run_miner(MINER2, KEYLESS, a.miner2_cpus, 1)
        self.started_helpers |= {MINER1, MINER2}
        self.run_apiclient()
        self.started_helpers.add(APICLIENT)
        threading.Thread(target=self.sampler, daemon=True).start()

    # ------------------------------------------------------------- phases --

    def set_phase(self, name: str) -> None:
        self.phase = name
        x = self.reference()
        self.event("phase-start", height=x[1]["height"] if x else None,
                   difficulty=x[1]["difficulty"] if x else None)

    def base_hashrate(self) -> float | None:
        h1, h2 = self.hashrates.get(MINER1), self.hashrates.get(MINER2)
        return h1 + h2 if h1 and h2 else None

    def ramp(self) -> None:
        """Under rule A the difficulty approaches what the hashrate justifies
        with a time constant of 3,600 s, so from devnet's initial difficulty
        (200) two weak miners would need about 1.6 h to reach 60 s blocks.
        The strong miner of phase 2 runs until the difficulty is 95 % of
        60 s x (miner1 + miner2), and the chain then settles on the two."""
        self.set_phase("ramp")
        t0 = time.time()
        self.run_miner(BIG, KEYLESS_BIG, self.a.big_cpus, self.a.big_threads)
        boost_end = None
        target = None
        limit = self.scaled(self.a.ramp_seconds)
        while time.time() - t0 < limit:
            self.sleep(10)
            base = self.base_hashrate()
            r = self.reference()
            if boost_end is None and base and r:
                target = TARGET * base
                if int(r[1]["difficulty"]) >= 0.95 * target or time.time() - t0 > limit / 2:
                    dn.docker("stop", "-t", "10", BIG, timeout=60)
                    self.save_logs(BIG)
                    boost_end = time.time()
                    self.event("ramp-boost-off", seconds=round(boost_end - t0), height=r[1]["height"],
                               difficulty=r[1]["difficulty"], target=round(target), base_hashrate=round(base),
                               big_hashrate=self.hashrates.get(BIG))
            if boost_end and time.time() - boost_end > self.scaled(self.a.settle_seconds):
                break
        if boost_end is None:
            dn.docker("stop", "-t", "10", BIG, timeout=60)
        diffs, gaps = self.chain_difficulty(1, 15)
        x = self.reference()
        self.results["ramp"] = {"seconds": round(time.time() - t0), "height": x[1]["height"] if x else None,
                                "difficulty": x[1]["difficulty"] if x else None,
                                "boost_seconds": round(boost_end - t0) if boost_end else None,
                                "target_difficulty": round(target) if target else None,
                                "mean_interval_last15": round(statistics.mean(gaps), 1) if gaps else None,
                                "hashrates": dict(self.hashrates)}
        self.event("ramp-done", **self.results["ramp"])

    def start_transactions(self) -> None:
        self.run_walletd()
        self.started_helpers.add(WALLETD)
        self.event("walletd-started", container=WALLETD, host=node(WALLETD_HOST))
        if self.a.exsim:
            dn.docker("rm", "-f", EXSIM)
            dn.docker("run", "-d", "--name", EXSIM, "--network", "none", "--cpus", "1.5", "--memory", "2g",
                      "--memory-swap", "2g", "--label", "qbq-soak=1", self.a.tools_image, "python3", "/opt/qubiqoin/tools/exchange-sim/exchange_sim.py",
                      "--bin", "/usr/local/bin", "--work", "/work/exsim", check=True)
            self.event("exsim-started", container=EXSIM)

    def steady(self, name: str, seconds: float) -> None:
        self.set_phase(name)
        t0 = time.time()
        h0 = (self.reference() or (0, {"height": 0}))[1]["height"]
        self.sleep(self.scaled(seconds))
        diffs, gaps = self.chain_difficulty(1, 30)
        h1 = (self.reference() or (0, {"height": 0}))[1]["height"]
        res = {"seconds": round(time.time() - t0), "blocks": h1 - h0,
               "mean_interval_last30": round(statistics.mean(gaps), 1) if gaps else None,
               "median_difficulty_last30": int(statistics.median(diffs)) if diffs else None,
               "hashrates": dict(self.hashrates)}
        self.results[name] = res
        self.event(f"{name}-done", **res)

    def partition(self) -> None:
        a = self.a
        self.set_phase("partition")
        before = self.infos(IDS)
        t_cut = time.time()
        self.side_grace_until = t_cut + 150
        self.partitioned = True
        for i in (3, 4):
            dn.docker("network", "disconnect", NET_B, node(i), check=True)
        self.event("cut", nets={f"node{i}": sorted(json.loads(dn.inspect(node(i), "{{json .NetworkSettings.Networks}}")))
                                for i in IDS}, heights={i: (x or {}).get("height") for i, x in before.items()})
        self.sleep(self.scaled(a.partition_seconds))
        infos = self.infos(IDS)
        a_tip, b_tip = infos[1], infos[6]
        fork = dn.Test.fork_height.__get__(self)(1, 6, min(a_tip["height"], b_tip["height"])) \
            if a_tip and b_tip else None
        side_a_agree = len({infos[i]["tip"] for i in SIDES[0] if infos[i]}) == 1
        side_b_agree = len({infos[i]["tip"] for i in SIDES[1] if infos[i]}) == 1
        work_a = int(self.header(1, a_tip["tip"])["work"])
        work_b = int(self.header(6, b_tip["tip"])["work"])
        heavy_side, heavy = ("B", b_tip) if work_b > work_a else ("A", a_tip)
        heavy_node = 6 if heavy_side == "B" else 1
        pre = {"fork_height": fork, "side_a": {"height": a_tip["height"], "tip": a_tip["tip"], "work": str(work_a),
                                               "own_blocks": a_tip["height"] - (fork or 0), "agree": side_a_agree},
               "side_b": {"height": b_tip["height"], "tip": b_tip["tip"], "work": str(work_b),
                          "own_blocks": b_tip["height"] - (fork or 0), "agree": side_b_agree},
               "heavier": heavy_side, "partitioned_seconds": round(time.time() - t_cut),
               "peers": {i: (x or {}).get("peers") for i, x in infos.items()}}
        self.event("before-heal", **pre)
        # Heal with the miners still running.
        t_heal = time.time()
        for i in (3, 4):
            dn.docker("network", "connect", "--alias", f"node{i}", NET_B, node(i), check=True)
        t_conn = time.time()
        self.partitioned = False
        self.side_grace_until = time.time() + a.heal_timeout
        reached: dict[int, float] = {}
        deadline = t_conn + a.heal_timeout
        target_h, target_hash = heavy["height"], heavy["tip"]
        while time.time() < deadline and len(reached) < len(IDS):
            for i in IDS:
                if i in reached:
                    continue
                h = self.header(i, target_h)
                if h and h["hash"] == target_hash:
                    reached[i] = round(time.time() - t_conn, 1)
            time.sleep(0.5)
        ok_all, took_all, d_all = self.wait_all_agree(300)
        self.side_grace_until = time.time() + 60
        reorgs = {}
        for i in IDS:
            for ln in self.logs_since(node(i), str(int(t_heal) - 5)):
                if "reorganized chain" in ln:
                    reorgs.setdefault(f"node{i}", []).append(ln.split("reorganized chain", 1)[1].strip()[:120])
        sups = {}
        for i in IDS:
            s = self.api(i, "/v1/supply")
            sups[f"node{i}"] = bool(s) and s["issued"] == s["pool"] + s["unpaid_credits"] + s["utxo_total"]
        bans = {f"node{i}": (self.api(i, "/v1/node/self") or {}).get("local_bans") for i in IDS if i != PUBLIC}
        res = {**pre, "heal_connect_seconds": round(t_conn - t_heal, 1),
               "seconds_to_heavier_block": {f"node{i}": v for i, v in reached.items()},
               "all_on_heavier_chain": len(reached) == len(IDS),
               "all_same_tip_after": ok_all, "all_same_tip_seconds": round(took_all, 1), "tips": d_all,
               "reorganizations_logged": reorgs, "supply_ok": sups, "local_bans": bans,
               "heavier_node": heavy_node}
        self.results["partition"] = res
        self.event("healed", **res)
        if len(reached) < len(IDS):
            self.violation("partition-heal", "not every node reached the heavier chain after the heal", res)
        self.sleep(self.scaled(600))

    def kill(self, i: int, reason: str, startup_kill: float | None = None) -> dict:
        pre = self.api(i, "/v1/info") or {}
        self.down.add(i)
        state_before = dn.inspect(node(i), "{{.State.Status}}")
        t_kill = time.time()
        dn.docker("kill", node(i), check=True)
        state = dn.inspect(node(i), "status={{.State.Status}} exit={{.State.ExitCode}} oom={{.State.OOMKilled}}")
        down_for = self.rng.uniform(self.a.kill_down_min, self.a.kill_down_max) * max(self.a.scale, 0.2)
        self.sleep(down_for)
        startup = None
        if startup_kill is not None:
            dn.docker("start", node(i), check=True)
            time.sleep(startup_kill)
            dn.docker("kill", node(i), check=True)
            startup = {"after_seconds": startup_kill,
                       "lived": dn.inspect(node(i), "{{.State.StartedAt}} {{.State.FinishedAt}}")}
            time.sleep(5)
        dn.docker("start", node(i), check=True)
        t_start = time.time()
        self.down_windows.append((t_kill, t_start, i))
        started_at = dn.inspect(node(i), "{{.State.StartedAt}}")
        deps = self.restart_dependents(i)
        first = None
        while time.time() - t_start < 120 and first is None:
            first = self.api(i, "/v1/info")
            if first is None:
                time.sleep(0.2)
        t_api = time.time() - t_start
        ok, took, last = self.wait_caught_up(i, 900)
        lines = self.logs_since(node(i), started_at)
        loaded = [ln for ln in lines if "chain loaded" in ln]
        notes = [ln for ln in lines if "chain database:" in ln]
        errors = [ln for ln in lines if " ERROR " in ln or "panicked" in ln]
        s = self.api(i, "/v1/supply")
        sup_ok = bool(s) and s["issued"] == s["pool"] + s["unpaid_credits"] + s["utxo_total"]
        self.down.discard(i)
        self.grace[i] = time.time() + 120
        rec = {"node": i, "reason": reason, "state_before": state_before, "peers_before": pre.get("peers"),
               "height_at_kill": pre.get("height"), "state_after_kill": state, "down_seconds": round(t_start - t_kill, 1),
               "startup_kill": startup, "restarted": deps, "api_seconds": round(t_api, 2),
               "first_height": (first or {}).get("height"), "caught_up": ok,
               "caught_up_seconds_after_start": round(t_api + took, 2), "last": last,
               "chain_loaded": [ln.split("chain loaded", 1)[1][:90] for ln in loaded],
               "database_notes": notes[:5], "error_lines": errors[:10], "supply_ok": sup_ok}
        self.event("kill", **rec)
        if not ok or not sup_ok or errors:
            self.violation(f"kill:{i}:{int(t_kill)}", f"node{i} did not come back cleanly after SIGKILL", rec)
        return rec

    def kills(self, plan: list[tuple[int | str, str, float | None]], name: str) -> None:
        recs = []
        for target, reason, startup in plan:
            if target == "most-peers":
                infos = {i: x for i, x in self.infos([i for i in IDS if i not in self.down]).items() if x}
                target = max(infos, key=lambda k: infos[k]["peers"])
                reason = f"most peers ({infos[target]['peers']})"
            elif target == "random":
                target = self.rng.choice([i for i in IDS if i not in (MINER_HOST[MINER1], MINER_HOST[MINER2])]
                                         if self.phase == "recovery" else IDS)
            recs.append(self.kill(int(target), reason, startup))
            self.sleep(self.scaled(self.a.kill_gap))
        self.results.setdefault("kills", []).extend(recs)

    def resync(self, i: int, label: str) -> None:
        ref = self.reference(exclude=[i])
        self.down.add(i)
        self.save_logs(node(i))
        dn.docker("rm", "-f", node(i), check=True)
        dn.docker("volume", "rm", node(i), check=True)
        dn.docker("volume", "create", "--label", "qbq-soak=1", node(i), check=True)
        self.log_seen.pop(node(i), None)
        t0 = time.time()
        self.run_node(i)
        deps = self.restart_dependents(i)
        t_api = None
        timeline = []
        while time.time() - t0 < 120:
            x = self.api(i, "/v1/info")
            if x:
                t_api = time.time() - t0
                break
            time.sleep(0.2)
        target = ref[1]["height"] if ref else 0
        synced_at = None
        deadline = t0 + 1800
        while time.time() < deadline:
            x = self.api(i, "/v1/info")
            if x:
                timeline.append((round(time.time() - t0, 1), x["height"], x["peers"]))
                if x["height"] >= target and synced_at is None:
                    synced_at = time.time() - t0
                    break
            time.sleep(1.0)
        ok, took, last = self.wait_caught_up(i, 300)
        s = self.api(i, "/v1/supply")
        sup_ok = bool(s) and s["issued"] == s["pool"] + s["unpaid_credits"] + s["utxo_total"]
        x = self.api(i, "/v1/info") or {}
        speed = None
        if synced_at and t_api is not None and synced_at > t_api:
            speed = round(target / (synced_at - t_api), 1)
        self.down.discard(i)
        self.grace[i] = time.time() + 120
        rec = {"node": i, "target_height_at_start": target, "api_seconds": round(t_api, 2) if t_api else None,
               "seconds_to_target": round(synced_at, 1) if synced_at else None, "blocks_per_second": speed,
               "caught_up_with_tip": ok, "caught_up_seconds_after_target": round(took, 1), "last": last,
               "peers_after": x.get("peers"), "supply_ok": sup_ok, "restarted": deps,
               "timeline": timeline[:: max(1, len(timeline) // 40)]}
        self.results[label] = rec
        self.event(label, **rec)
        if not ok or not sup_ok:
            self.violation(f"resync:{i}", f"node{i} did not resync cleanly", rec)

    def burst(self) -> None:
        dn.docker("rm", "-f", APIBURST)
        p = dn.docker("run", "--rm", "--name", APIBURST, "--network", NET_B, "--cpus", "0.25", "--memory", "128m",
                      *dn.HARDEN, "--label", "qbq-soak=1", self.a.tools_image, "python3",
                      "/opt/qubiqoin/tools/devnet/soak/apiclient.py", "burst", "--url", f"http://node{PUBLIC}:42334",
                      "--requests", "1500", "--threads", "8", timeout=600)
        for ln in p.stdout.splitlines():
            if ln.startswith("apiclient "):
                ev = json.loads(ln[10:])
                self.results.setdefault("bursts", []).append(ev)
                self.event("api-burst", **ev)

    def tenfold(self) -> None:
        a = self.a
        diffs, gaps = self.chain_difficulty(1, 30)
        base = int(statistics.median(diffs)) if diffs else None
        x = self.reference()
        self.set_phase("10x")
        t_join = time.time()
        h_join = x[1]["height"] if x else None
        self.run_miner(BIG, KEYLESS_BIG, a.big_cpus, a.big_threads)
        curve = []
        cpus = a.big_cpus
        adjust = []
        next_adjust = t_join + 120
        while time.time() - t_join < self.scaled(a.tenfold_seconds):
            self.sleep(min(60, a.sample))
            r = self.reference()
            others, big = self.base_hashrate(), self.hashrates.get(BIG)
            if r:
                curve.append((round(time.time() - t_join), r[1]["height"], int(r[1]["difficulty"]),
                              round(big / others, 2) if others and big else None))
            # The host is shared: hold the strong miner near ten times the others' measured
            # hashrate, within the CPU budget (--big-cpus-max).
            if time.time() >= next_adjust and others and big:
                ratio = big / others
                want = min(a.big_cpus_max, max(1.0, round(cpus * 10.0 / ratio, 2)))
                if abs(want - cpus) / cpus > 0.1:
                    dn.docker("update", "--cpus", str(want), BIG)
                    adjust.append({"after_seconds": round(time.time() - t_join), "ratio_before": round(ratio, 2),
                                   "cpus": want})
                    self.event("10x-adjust", ratio=round(ratio, 2), base=round(others), big=round(big),
                               cpus_from=cpus, cpus_to=want)
                    cpus = want
                next_adjust = time.time() + 300
        big_rate = self.hashrates.get(BIG)
        dn.docker("stop", "-t", "10", BIG, timeout=60)
        self.save_logs(BIG)
        t_leave = time.time()
        r = self.reference()
        peak = int(r[1]["difficulty"]) if r else None
        self.results["10x"] = {"baseline_difficulty": base, "baseline_mean_interval": round(statistics.mean(gaps), 1)
                               if gaps else None, "t_join": t_join, "t_leave": t_leave, "height_join": h_join,
                               "height_leave": r[1]["height"] if r else None, "difficulty_at_leave": peak,
                               "peak_ratio": round(peak / base, 2) if peak and base else None,
                               "hashrates_during": {MINER1: self.hashrates.get(MINER1), MINER2: self.hashrates.get(MINER2),
                                                    BIG: big_rate}, "cpu_adjustments": adjust, "curve": curve}
        self.event("10x-left", **{k: v for k, v in self.results["10x"].items() if k != "curve"})

    def recovery(self) -> None:
        a = self.a
        self.set_phase("recovery")
        res = self.results["10x"]
        base = res["baseline_difficulty"]
        t_leave = res["t_leave"]
        side = [(20 * 60, "burst"), (30 * 60, "kills"), (75 * 60, "resync"), (130 * 60, "burst"),
                (150 * 60, "kills2")]
        done = set()
        within = 0
        returned_at = None
        curve = []
        limit = self.scaled(a.recovery_max_seconds)
        while time.time() - t_leave < limit:
            el = time.time() - t_leave
            for at, what in side:
                if what not in done and el >= at * a.scale:
                    done.add(what)
                    if what.startswith("burst"):
                        self.burst()
                    elif what == "kills":
                        self.kills([(3, "recovery: bridge node", None), (PUBLIC, "recovery: public API node", None),
                                    (WALLETD_HOST, "recovery: walletd host", None)], "kills-recovery")
                    elif what == "kills2":
                        self.kills([("random", "recovery: random", None)], "kills-recovery-2")
                    elif what == "resync":
                        self.resync(3, "resync-2")
            r = self.reference()
            if r and base:
                d = int(r[1]["difficulty"])
                curve.append((round(time.time() - t_leave), r[1]["height"], d))
                if d <= 1.2 * base:
                    within += 1
                    if within >= 3 and returned_at is None:
                        returned_at = round(time.time() - t_leave)
                        self.event("difficulty-returned", seconds_after_leave=returned_at, difficulty=d, baseline=base)
                else:
                    within = 0
            if returned_at is not None and len(done) == len(side) and \
                    time.time() - t_leave >= self.scaled(a.recovery_min_seconds):
                break
            self.sleep(min(60, a.sample))
        for at, what in side:  # anything the early return skipped
            if what not in done and what == "resync":
                self.resync(3, "resync-2")
        res["recovery_curve"] = curve
        res["returned_within_20pct_seconds_polled"] = returned_at
        self.event("recovery-done", returned_within_20pct_seconds_polled=returned_at, samples=len(curve))

    def final(self) -> None:
        a = self.a
        self.steady("final", a.final_seconds)
        self.phase = "shutdown"
        codes = {}
        for name in (MINER1, MINER2, WALLETD, APICLIENT):
            self.helper_down[name] = float("inf")
        for name in (MINER1, MINER2):
            dn.docker("stop", "-t", "10", name, timeout=60)
            codes[name] = dn.inspect(name, "{{.State.ExitCode}}")
        ok, took, d = self.wait_all_agree(300)
        self.sleep(max(a.sample * 1.5, 30))  # one more sample with everybody still
        self.stop_sampler.set()
        sups = {}
        for i in IDS:
            s = self.api(i, "/v1/supply")
            sups[f"node{i}"] = s
        works = {f"node{i}": (self.header(i, (self.api(i, "/v1/info") or {}).get("tip", "0")) or {}).get("work")
                 for i in IDS}
        selfs = {f"node{i}": self.api(i, "/v1/node/self") for i in IDS if i != PUBLIC}
        # walletd: the generator stops the daemon cleanly on SIGTERM.
        t = time.time()
        dn.docker("stop", "-t", "60", WALLETD, timeout=120)
        codes[WALLETD] = (dn.inspect(WALLETD, "{{.State.ExitCode}}"), round(time.time() - t, 1))
        dn.docker("stop", "-t", "5", APICLIENT, timeout=60)
        for name in [node(i) for i in IDS] + [MINER1, MINER2, WALLETD, APICLIENT, EXSIM, BIG]:
            self.save_logs(name)
        stops = {}
        for i in IDS:
            t = time.time()
            dn.docker("stop", "-t", "30", node(i), timeout=120)
            stops[f"node{i}"] = (dn.inspect(node(i), "{{.State.ExitCode}}"), round(time.time() - t, 1))
            self.save_logs(node(i))
        books = {}
        for i in IDS:
            p = dn.docker("run", "--rm", "--network", "none", "--entrypoint", "ls", "-v", f"{node(i)}:/d:ro",
                          a.image, "-1", "/d")
            books[f"node{i}"] = sorted(p.stdout.split())
        adv = {}
        for i in IDS:
            worst = cur = 0
            for ln in self.special.get(node(i), []):
                if "starting, data in" in ln:
                    cur = 0
                elif "peers see this node" in ln:
                    cur += 1
                    worst = max(worst, cur)
            adv[f"node{i}"] = worst
        res = {"all_agree_after_miners_stopped": ok, "agree_seconds": round(took, 1), "tips": d,
               "supply": sups, "tip_work": works, "node_self": selfs, "stop_codes": stops, "helper_codes": codes,
               "peer_books": books, "advertising_lines_max_per_lifetime": adv}
        self.results["final"] = res
        self.event("final", **res)
        bad = [k for k, v in stops.items() if str(v[0]) != "0"]
        if bad:
            self.violation("clean-stop", "a node did not stop with exit status 0", stops)
        if not ok:
            self.violation("final-agree", "the nodes did not agree once mining had stopped", d)
        if len({w for w in works.values()}) != 1:
            self.violation("final-work", "the nodes report different total work at the end", works)
        for k, s in sups.items():
            if not s or s["issued"] != s["pool"] + s["unpaid_credits"] + s["utxo_total"] \
                    or s["issued"] != dn.issued_through(s["height"]):
                self.violation(f"final-supply:{k}", "supply invariant broken at the end", s)

    def chain_dump(self) -> None:
        """The final main chain, from node2, read by the generator's helper inside its namespace."""
        dn.docker("start", node(WALLETD_HOST))
        time.sleep(5)
        p = dn.docker("run", "--rm", "--network", f"container:{node(WALLETD_HOST)}", "--entrypoint", "python3",
                      self.a.tools_image, "/opt/qubiqoin/tools/devnet/soak/txgen.py", "headers", "--txs",
                      timeout=3600)
        (self.out / "chain.jsonl").write_text(p.stdout, encoding="utf-8")
        dn.docker("stop", "-t", "30", node(WALLETD_HOST), timeout=120)
        self.event("chain-dumped", lines=len(p.stdout.splitlines()), stderr=p.stderr[-300:])

    def exsim_result(self) -> None:
        state = dn.inspect(EXSIM, "{{.State.Status}} {{.State.ExitCode}}")
        p = dn.docker("logs", EXSIM, timeout=120)
        lines = (p.stdout + p.stderr).splitlines()
        summary = [ln for ln in lines if " passed, " in ln]
        fails = [ln for ln in lines if ln.startswith("[FAIL]")]
        self.results["exsim"] = {"state": state, "summary": summary[-1:] if summary else None,
                                 "fails": fails[:20], "lines": len(lines)}
        (self.out / "logs" / f"{EXSIM}.log").write_text(p.stdout + p.stderr, encoding="utf-8")
        self.event("exsim", **self.results["exsim"])

    # ---------------------------------------------------------------- run --

    def run(self) -> int:
        a = self.a
        self.event("start", args={k: str(v) for k, v in vars(a).items()})
        want = set(a.phases.split(",")) if a.phases != "all" else None

        def on(name: str) -> bool:
            return want is None or name in want

        try:
            self.setup()
            self.ramp()
            self.start_transactions()
            if on("steady-1"):
                self.steady("steady-1", a.steady1_seconds)
            if on("partition"):
                self.partition()
            if on("kills"):
                self.set_phase("kills")
                self.kills([("most-peers", "", None), ("random", "random", None),
                            (WALLETD_HOST, "walletd host", None), (MINER_HOST[MINER1], "miner1 host", None),
                            ("random", "random", 1.0), ("random", "random", None)], "kills")
            if on("resync-1"):
                self.set_phase("resync-1")
                self.resync(4, "resync-1")
            if on("10x"):
                self.steady("steady-2", a.steady2_seconds)
                self.tenfold()
                self.recovery()
            if a.exsim:
                self.exsim_result()
            self.final()
            self.chain_dump()
        except Exception as e:  # noqa: BLE001
            self.violation("driver-exception", "the driver stopped with an exception",
                           {"error": repr(e), "trace": traceback.format_exc()[-2000:]})
        finally:
            self.stop_sampler.set()
            for name in [node(i) for i in IDS] + [MINER1, MINER2, BIG, WALLETD, APICLIENT, EXSIM]:
                try:
                    self.save_logs(name)
                except Exception:  # noqa: BLE001
                    pass
            self.summary()
            if not a.keep:
                self.cleanup()
        return 1 if self.violation_count else 0

    def summary(self) -> None:
        s = {"started": datetime.fromtimestamp(self.t0, timezone.utc).isoformat(timespec="seconds"),
             "ended": now_iso(), "duration_seconds": round(time.time() - self.t0), "samples": self.samples,
             "violations": self.violation_count, "violations_active_at_end": sorted(self.active_violations),
             "warn_error": self.warn, "txgen_last": self.txgen_last, "txgen_events": self.txgen_events,
             "api_totals": self.api_totals, "hashrates": self.hashrates, "results": self.results,
             "special_lines": {k: v[-200:] for k, v in self.special.items()}}
        (self.out / "summary.json").write_text(json.dumps(s, indent=1, default=str), encoding="utf-8")
        print(f"summary written; violations: {self.violation_count}", flush=True)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--out", type=Path, default=HERE.parents[1] / ".local" / "soak" / "x")
    r.add_argument("--image", default="qbq-soak-node:1")
    r.add_argument("--tools-image", default="qbq-soak-tools:1")
    r.add_argument("--scale", type=float, default=1.0, help="multiplies every phase duration")
    r.add_argument("--sample", type=float, default=60.0, help="seconds between samples")
    r.add_argument("--seed", type=int, default=20261205)
    r.add_argument("--node-cpus", type=float, default=0.5)
    r.add_argument("--walletd-cpus", type=float, default=1.0)
    r.add_argument("--miner1-cpus", type=float, default=0.1)
    r.add_argument("--miner2-cpus", type=float, default=0.2)
    r.add_argument("--big-cpus", type=float, default=3.0, help="10 x (miner1 + miner2)")
    r.add_argument("--big-threads", type=int, default=4)
    r.add_argument("--big-cpus-max", type=float, default=3.2,
                   help="the 10x miner's quota is adjusted towards 10 x the others' hashrate, up to this")
    r.add_argument("--api-rate", type=float, default=4.0)
    r.add_argument("--tx-cycle", type=float, default=60.0)
    r.add_argument("--ramp-seconds", type=float, default=2400, help="at most, boost included")
    r.add_argument("--settle-seconds", type=float, default=600, help="after the boost")
    r.add_argument("--steady1-seconds", type=float, default=1800)
    r.add_argument("--partition-seconds", type=float, default=1200)
    r.add_argument("--heal-timeout", type=float, default=600)
    r.add_argument("--kill-gap", type=float, default=240)
    r.add_argument("--kill-down-min", type=float, default=15)
    r.add_argument("--kill-down-max", type=float, default=120)
    r.add_argument("--steady2-seconds", type=float, default=1200)
    r.add_argument("--tenfold-seconds", type=float, default=1800)
    r.add_argument("--recovery-min-seconds", type=float, default=9600)
    r.add_argument("--recovery-max-seconds", type=float, default=16200)
    r.add_argument("--final-seconds", type=float, default=600)
    r.add_argument("--diverge-samples", type=int, default=5)
    r.add_argument("--no-exsim", dest="exsim", action="store_false")
    r.add_argument("--phases", default="all",
                   help="for trials: comma-separated subset of steady-1,partition,kills,resync-1,10x "
                        "(setup, ramp, transactions and final always run)")
    r.add_argument("--keep", action="store_true", help="leave containers, volumes and networks")
    sub.add_parser("cleanup")
    a = ap.parse_args()
    if a.cmd == "cleanup":
        Soak.cleanup(None)
        return 0
    a.out = a.out.resolve()
    return Soak(a).run()


if __name__ == "__main__":
    sys.exit(main())
