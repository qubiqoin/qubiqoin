#!/usr/bin/env python3
"""Multi-container devnet test: a real partition, a hard kill, loss of the first node.

Runs on the host. Starts deploy/docker/compose.devnet.yml (four nodes in
separate containers and one CPU miner on a private Docker network) and
checks, through each node's public API only:

  1. every node is healthy, on devnet, with the same genesis block;
  2. blocks are mined, all four nodes agree on the tip, and the supply
     invariant holds on each:  issued == pool + unpaid_credits + utxo_total
     and issued == 5 QBQ x height;
  3. PARTITION. node3 and node4 are taken off the shared network with
     `docker network disconnect` (they keep a second network of their own),
     a second miner starts on that side, and both sides mine until each has
     at least --partition-blocks blocks of its own; the two sides have
     different tips;
  4. HEAL. Both miners are stopped, both sides' tips and total work are
     recorded, node3 and node4 are connected to the shared network again,
     and all four nodes must converge on the tip of the side with more work.
     The time that takes is measured. The supply invariant must hold on all
     four afterwards;
  5. HARD KILL. While the miner runs, node2 is killed with `docker kill`
     (SIGKILL) right after a block arrives, several times. Each time it is
     started again on the same volume and must open its database, report a
     state that satisfies the supply invariant and lies on the main chain,
     and catch up. Then it is killed five more times within the first two
     seconds after `docker start`, while it opens its database and catches
     up, and must come back consistent again;
  6. LOSS OF THE FIRST NODE. node1, the node the others were given, is
     stopped. The others keep mining and agreeing, and a brand-new fifth
     container that is given only one survivor's address syncs the chain;
  7. no node banned a peer (every peer here is an honest node), and no node
     kept changing the address it advertises;
  8. every node stops cleanly on `docker stop` (SIGTERM): exit status 0,
     within the grace period, with the peer book on its volume.

With --long-partition the script runs another scenario instead of 3 to 6:
node3 and node4 are cut off; their side mines --light-blocks (170) blocks and
its miner stops; the other side keeps mining until it is --ahead-blocks (150)
blocks higher, which takes about a minute per block; then node3 and node4
are connected again, and every node must be on the heavier tip within
--converge-timeout (600) seconds, with the supply invariant holding and
nobody banned; then mining resumes and all four must follow.

    python tools/devnet/docker_net.py --long-partition --ahead-blocks 150
    python tools/devnet/docker_net.py --long-partition --ahead-blocks 600 --name-prefix qbq-lp

How the API is reached: `docker exec <node> qubiqoin-healthcheck --print
<path>`. The probe is part of the runtime image (it is the image's health
check); it can only send a GET to the loopback of its own container. Nothing
is published on the host and the nodes' API never leaves their containers.

Everything this script creates is named qbq-dn-* or qbq-devnet* (or after
--name-prefix, which must start with qbq-), and it removes all of it at the
end (unless --keep). It never touches any other container, network or
volume. Devnet only, --no-seeds, internal networks.

    python tools/devnet/docker_net.py --image qubiqoin:0.1.0

Standard library only. Needs Docker with the compose plugin. Exit status 0
means every check passed.
"""

from __future__ import annotations

import argparse
import calendar
import concurrent.futures
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools" / "refimpl"))
from qbqref.address import encode_address  # noqa: E402

COIN = 100_000_000
HALVING = 2_100_000

DEFAULT_PREFIX = "qbq-dn"
PREFIX = DEFAULT_PREFIX
PROJECT = "qbq-devnet"
NET = "qbq-devnet"
ISLAND = "qbq-devnet-island"
NODES = {i: f"qbq-dn-node{i}" for i in range(1, 6)}
MINER_A = "qbq-dn-miner"      # the compose file's miner, in node1's network namespace
MINER_B = "qbq-dn-miner-b"    # the isolated side's miner, in node3's
MINER_C = "qbq-dn-miner-c"    # after the heal, in node1's
MINER_D = "qbq-dn-miner-d"    # after node1 is gone, in node2's
VOLUME5 = "qbq-dn-node5"
EXTRA_CONTAINERS = [MINER_B, MINER_C, MINER_D, NODES[5]]


def set_names(prefix: str) -> None:
    """Names of everything a run creates. With the default prefix they are the
    compose file's own defaults (qbq-dn-*, qbq-devnet); another prefix gives a
    second, independent devnet, so that two runs can go on side by side."""
    global PREFIX, PROJECT, NET, ISLAND, NODES, MINER_A, MINER_B, MINER_C, MINER_D
    global VOLUME5, EXTRA_CONTAINERS
    if not prefix.startswith("qbq-"):
        raise SystemExit("--name-prefix must start with qbq-")
    PREFIX = prefix
    PROJECT = "qbq-devnet" if prefix == DEFAULT_PREFIX else prefix
    NET = "qbq-devnet" if prefix == DEFAULT_PREFIX else f"{prefix}-net"
    ISLAND = f"{NET}-island"
    NODES = {i: f"{prefix}-node{i}" for i in range(1, 6)}
    MINER_A = f"{prefix}-miner"
    MINER_B = f"{prefix}-miner-b"
    MINER_C = f"{prefix}-miner-c"
    MINER_D = f"{prefix}-miner-d"
    VOLUME5 = f"{prefix}-node5"
    EXTRA_CONTAINERS = [MINER_B, MINER_C, MINER_D, NODES[5]]

# The hardening the compose file gives its containers, for the ones started here.
HARDEN = ["--cap-drop", "ALL", "--security-opt", "no-new-privileges:true", "--read-only"]


def issued_through(height: int) -> int:
    assert height < HALVING
    return 5 * COIN * height


def run(args: list[str], timeout: float = 180, check: bool = False, env: dict | None = None):
    p = subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env,
                       encoding="utf-8", errors="replace")
    if check and p.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} -> {p.returncode}: {p.stderr.strip()[:400]}")
    return p


def docker(*args: str, timeout: float = 180, check: bool = False):
    return run(["docker", *args], timeout=timeout, check=check)


def api(container: str, path: str):
    """GET `path` from the node in `container`, over that container's loopback."""
    try:
        p = docker("exec", container, "qubiqoin-healthcheck", "--print", path, timeout=30)
    except subprocess.TimeoutExpired:
        return None
    if p.returncode != 0:
        return None
    try:
        return json.loads(p.stdout)
    except ValueError:
        return None


def inspect(container: str, fmt: str) -> str:
    return docker("inspect", "-f", fmt, container).stdout.strip()


def parse_ns(stamp: str) -> int | None:
    """An RFC 3339 time as Docker prints it (2026-12-04T02:45:59.500132114Z) in nanoseconds."""
    try:
        base, _, frac = stamp.rstrip("Z").partition(".")
        secs = calendar.timegm(time.strptime(base, "%Y-%m-%dT%H:%M:%S"))
        return secs * 1_000_000_000 + int((frac + "000000000")[:9])
    except (ValueError, IndexError):
        return None


class Test:
    def __init__(self, a):
        self.a = a
        self.image = a.image
        self.compose = str(a.compose)
        self.work = a.work
        self.results: list[tuple[str, bool, str]] = []
        self.facts: dict[str, object] = {}
        self.pool = concurrent.futures.ThreadPoolExecutor(max_workers=8)
        self.t_start = time.time()

    # -- reporting -----------------------------------------------------------

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.results.append((name, bool(ok), detail))
        stamp = f"{time.time() - self.t_start:7.1f}s"
        print(f"[{'PASS' if ok else 'FAIL'}] {stamp} {name}" + (f": {detail}" if detail else ""), flush=True)
        return bool(ok)

    def note(self, text: str) -> None:
        print(f"[note] {time.time() - self.t_start:7.1f}s {text}", flush=True)

    # -- the API of several nodes at once ------------------------------------

    def infos(self, ids: list[int]) -> dict[int, dict | None]:
        futs = {i: self.pool.submit(api, NODES[i], "/v1/info") for i in ids}
        return {i: f.result() for i, f in futs.items()}

    def info(self, i: int):
        return api(NODES[i], "/v1/info")

    def wait_api(self, i: int, timeout: float) -> float | None:
        t0 = time.time()
        while time.time() - t0 < timeout:
            if self.info(i) is not None:
                return time.time() - t0
            time.sleep(0.2)
        return None

    def wait_height(self, i: int, height: int, timeout: float) -> bool:
        deadline = time.time() + timeout
        while time.time() < deadline:
            inf = self.info(i)
            if inf and inf.get("height", -1) >= height:
                return True
            time.sleep(1.0)
        return False

    def wait_agree(self, ids: list[int], timeout: float) -> tuple[bool, str, float]:
        """Until all `ids` report the same (height, tip). Returns the time it took."""
        t0 = time.time()
        last = ""
        while time.time() - t0 < timeout:
            infos = self.infos(ids)
            if all(infos.values()):
                tips = {(x["height"], x["tip"]) for x in infos.values()}
                last = ", ".join(f"node{i}@{x['height']}" for i, x in infos.items())
                if len(tips) == 1:
                    tip = next(iter(tips))[1]
                    return True, f"{last} tip {tip[:16]}", time.time() - t0
            else:
                last = "no answer from " + ", ".join(f"node{i}" for i, x in infos.items() if not x)
            time.sleep(0.5)
        return False, last, time.time() - t0

    def supply(self, i: int) -> tuple[bool, str]:
        s = api(NODES[i], "/v1/supply")
        if not s:
            return False, "no answer"
        total = s["pool"] + s["unpaid_credits"] + s["utxo_total"]
        ok = s["issued"] == total and s["issued"] == issued_through(s["height"])
        return ok, (f"height {s['height']}: issued {s['issued']} = pool {s['pool']} + unpaid "
                    f"{s['unpaid_credits']} + utxo {s['utxo_total']}")

    def header(self, i: int, ident) -> dict | None:
        return api(NODES[i], f"/v1/header/{ident}")

    def fork_height(self, a: int, b: int, top: int) -> int:
        """The highest height at which nodes a and b have the same block."""
        lo, hi = 0, top  # invariant: same at lo; binary search for the last equal height
        while lo < hi:
            mid = (lo + hi + 1) // 2
            ha, hb = self.header(a, mid), self.header(b, mid)
            if ha and hb and ha["hash"] == hb["hash"]:
                lo = mid
            else:
                hi = mid - 1
        return lo

    # -- containers ----------------------------------------------------------

    def compose_cmd(self, *args: str, timeout: float = 300):
        env = dict(os.environ)
        env["QUBIQOIN_IMAGE"] = self.image
        env["QUBIQOIN_MINER_ADDRESS"] = self.addr_a
        if self.a.long_partition:
            # The compose file's miner only warms the chain up, slowly, so that
            # the fork lies where difficulty is still low (see long_partition).
            env["QUBIQOIN_MINER_THREADS"] = "1"
            env["QUBIQOIN_MINER_CPUS"] = str(self.a.warmup_cpus)
        else:
            env["QUBIQOIN_MINER_THREADS"] = str(self.a.threads_a)
            env["QUBIQOIN_MINER_CPUS"] = str(self.a.threads_a)
        env["QUBIQOIN_DEVNET_PREFIX"] = PREFIX
        env["QUBIQOIN_DEVNET_NETWORK"] = NET
        return run(["docker", "compose", "-f", self.compose, "-p", PROJECT, *args],
                   timeout=timeout, env=env)

    def start_miner(self, name: str, node: int, address: str, threads: int,
                    cpus: float | None = None) -> None:
        docker("rm", "-f", "-v", name)
        # --no-healthcheck: the image's health check asks a node, and this is a miner.
        docker("run", "-d", "--name", name, "--network", f"container:{NODES[node]}",
               "--init", "--no-healthcheck", "--cpus", str(threads if cpus is None else cpus),
               "--memory", "512m", *HARDEN,
               "--entrypoint", "qubiqoin-miner", self.image,
               "--node", "http://127.0.0.1:42334", "--address", address,
               "--backend", "cpu", "--threads", str(threads), "--json", check=True)

    def stop_container(self, name: str, grace: int = 30) -> tuple[int | None, float]:
        t0 = time.time()
        docker("stop", "-t", str(grace), name, timeout=grace + 60)
        took = time.time() - t0
        code = inspect(name, "{{.State.ExitCode}}")
        return (int(code) if code.lstrip("-").isdigit() else None), took

    def connect_event_ns(self, since: float, containers: list[str]) -> int | None:
        """Docker's time (ns) of the last `network connect` of `containers` to the shared network."""
        ids = {inspect(c, "{{.Id}}") for c in containers}
        # `--until` a little in the future: the command returns at that time.
        p = docker("events", "--since", str(int(since) - 60), "--until", str(int(time.time()) + 3),
                   "--filter", "type=network", "--filter", "event=connect",
                   "--format", "{{.TimeNano}} {{.Actor.Attributes.name}} {{.Actor.Attributes.container}}",
                   timeout=150)
        seen: dict[str, int] = {}
        for ln in p.stdout.splitlines():
            parts = ln.split()
            if len(parts) == 3 and parts[1] == NET and parts[2] in ids and parts[0].isdigit():
                seen[parts[2]] = int(parts[0])
        return max(seen.values()) if len(seen) == len(ids) else None

    def networks_of(self, name: str) -> list[str]:
        raw = inspect(name, "{{json .NetworkSettings.Networks}}")
        try:
            return sorted(json.loads(raw).keys())
        except ValueError:
            return []

    def save_logs(self) -> None:
        logs = self.work / "logs"
        logs.mkdir(parents=True, exist_ok=True)
        for name in [*NODES.values(), MINER_A, MINER_B, MINER_C, MINER_D]:
            p = docker("logs", "--timestamps", name)
            if p.returncode == 0:
                (logs / f"{name}.log").write_text(p.stdout + p.stderr, encoding="utf-8")

    def cleanup(self) -> None:
        """Removes exactly what this test creates, by name."""
        for name in EXTRA_CONTAINERS:
            docker("rm", "-f", "-v", name)
        self.compose_cmd("down", "-v", "--remove-orphans", "--timeout", "5")
        docker("network", "rm", ISLAND)
        docker("volume", "rm", VOLUME5)

    # -- what the logs and the nodes say about peers ---------------------------

    def log_checks(self, ids: list[int], running: list[int]) -> None:
        """Two things every run requires of every node, read from its own log
        and API. All peers in these tests are honest nodes of the same
        software, so:

        * no node may have banned a peer: no `locally banned peer` line in any
          log, and `local_bans` 0 in /v1/node/self of every node still running;
        * no node may keep changing the address it advertises. A node logs
          `peers see this node at X; advertising X:port` each time it changes
          it. In these tests a node's address changes at most four times in
          one process lifetime (start, the second network, leaving the shared
          network, returning to it); more than --max-advertising-lines such
          lines in one lifetime is a node that flips between its addresses.
        """
        a = self.a
        bans: dict[int, list[str]] = {}
        adv: dict[int, int] = {}
        for i in ids:
            p = docker("logs", NODES[i], timeout=300)
            if p.returncode != 0:
                continue
            worst = current = 0
            for ln in (p.stdout + p.stderr).splitlines():
                if "starting, data in" in ln:
                    current = 0
                elif "advertising" in ln and "peers see this node" in ln:
                    current += 1
                    worst = max(worst, current)
                elif "locally banned peer" in ln:
                    bans.setdefault(i, []).append(ln.strip()[:160])
            adv[i] = worst
        api_bans = {}
        for i in running:
            s = api(NODES[i], "/v1/node/self")
            api_bans[i] = s.get("local_bans") if s else None
        total = sum(len(v) for v in bans.values())
        self.check("no honest peer was banned by any node",
                   total == 0 and all(v == 0 for v in api_bans.values()),
                   f"`locally banned peer` log lines: {total}"
                   + ("" if not bans else " (" + "; ".join(
                       f"node{i}: {len(v)}, first: {v[0]}" for i, v in sorted(bans.items())) + ")")
                   + "; local_bans by API: " + ", ".join(f"node{i}: {v}" for i, v in api_bans.items()))
        self.check(f"no node keeps changing its advertised address (at most {a.max_advertising_lines} "
                   "`advertising` lines per process lifetime)",
                   bool(adv) and all(v <= a.max_advertising_lines for v in adv.values()),
                   ", ".join(f"node{i}: {v}" for i, v in sorted(adv.items())))
        self.facts["ban_log_lines"] = {f"node{i}": v[:20] for i, v in bans.items()}
        self.facts["advertising_lines_per_lifetime"] = {f"node{i}": v for i, v in adv.items()}

    # -- the test ------------------------------------------------------------

    def addresses(self) -> None:
        self.addr_a = encode_address("dqbq", hashlib.sha3_256(b"QUBIQOIN docker devnet miner A (no key)").digest())
        self.addr_b = encode_address("dqbq", hashlib.sha3_256(b"QUBIQOIN docker devnet miner B (no key)").digest())

    def main(self) -> None:
        a = self.a
        self.addresses()
        self.cleanup()
        self.start_network()
        before, t_part = self.partition()
        self.start_miner(MINER_B, 3, self.addr_b, a.threads_b)
        self.note(f"partition at height about {before['height']}; second miner ({a.threads_b} threads) "
                  f"started on node3, first miner ({a.threads_a} threads) still on node1")
        self.partition_heal_kill_loss(t_part)

    def start_network(self) -> None:
        """Steps 1 and 2: four nodes and a miner; blocks; agreement; supply."""
        a = self.a
        # 1. Four nodes and a miner.
        t0 = time.time()
        p = self.compose_cmd("up", "-d")
        if p.returncode != 0:
            raise RuntimeError("docker compose up failed: " + p.stderr[-600:])
        for i in (1, 2, 3, 4):
            if self.wait_api(i, 60) is None:
                raise RuntimeError(f"node{i} did not answer on its API")
        infos = self.infos([1, 2, 3, 4])
        self.check("four nodes answer on devnet",
                   all(x and x["network"] == "devnet" for x in infos.values()),
                   f"chain_id {infos[1]['chain_id']}, version {infos[1].get('version')}")
        genesis = {x["genesis"] for x in infos.values()}
        self.check("identical genesis hash", len(genesis) == 1, next(iter(genesis))[:16])
        users = {inspect(NODES[i], "{{.Config.User}}") for i in (1, 2, 3, 4)}
        self.check("containers run as the unprivileged user, read-only root, no capabilities",
                   users == {"40333:40333"}
                   and all(inspect(NODES[i], "{{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}}") == "true [ALL]"
                           for i in (1, 2, 3, 4)),
                   f"user {sorted(users)}")
        ports = {inspect(NODES[i], "{{json .HostConfig.PortBindings}}") for i in (1, 2, 3, 4)}
        internal = docker("network", "inspect", "-f", "{{.Internal}}", NET).stdout.strip()
        self.check("no port is published on the host and the network is internal",
                   ports <= {"{}", "null"} and internal == "true",
                   f"port bindings {sorted(ports)}, internal={internal}")

        # 2. Mining and agreement.
        ok = self.wait_height(1, 1, 180)
        self.check("first block mined", ok, f"{time.time() - t0:.1f} s after `compose up`")
        ok = self.wait_height(1, a.blocks, 1800)
        self.check(f"{a.blocks} blocks produced", ok, f"{time.time() - t0:.0f} s after `compose up`")
        ok, d, took = self.wait_agree([1, 2, 3, 4], 60)
        self.check("four nodes agree on the tip", ok, f"{d} (within {took:.1f} s)")
        for i in (1, 2, 3, 4):
            ok, d = self.supply(i)
            self.check(f"supply invariant on node{i}", ok, d)
        deadline = time.time() + 90
        health = {}
        while time.time() < deadline:
            health = {i: inspect(NODES[i], "{{.State.Health.Status}}") for i in (1, 2, 3, 4)}
            if set(health.values()) == {"healthy"}:
                break
            time.sleep(2)
        self.check("Docker health check reports healthy on all four",
                   set(health.values()) == {"healthy"}, str(health))
        peers = {i: x["peers"] for i, x in self.infos([1, 2, 3, 4]).items()}
        self.check("every node has at least two peers", all(v >= 2 for v in peers.values()),
                   ", ".join(f"node{i}: {v}" for i, v in peers.items()))

    def partition(self) -> tuple[dict, float]:
        """Step 3: node3 and node4 leave the shared network (they keep one of their own)."""
        docker("network", "create", "--internal", ISLAND, check=True)
        for i in (3, 4):
            docker("network", "connect", "--alias", f"node{i}", ISLAND, NODES[i], check=True)
        before = self.info(1)
        t_part = time.time()
        for i in (3, 4):
            docker("network", "disconnect", NET, NODES[i], check=True)
        nets = {i: self.networks_of(NODES[i]) for i in (1, 2, 3, 4)}
        self.check("node3 and node4 are off the shared network",
                   nets[1] == [NET] and nets[2] == [NET] and nets[3] == [ISLAND] and nets[4] == [ISLAND],
                   ", ".join(f"node{i}: {v}" for i, v in nets.items()))
        return before, t_part

    def reconnect(self) -> tuple[float, float]:
        """node3 and node4 return to the shared network. Returns the host time
        before the first and after the second `docker network connect`."""
        t_heal = time.time()
        for i in (3, 4):
            docker("network", "connect", "--alias", f"node{i}", NET, NODES[i], check=True)
        return t_heal, time.time()

    def partition_heal_kill_loss(self, t_part: float) -> None:
        """Steps 3 (mining on both sides) to 7 of the normal run."""
        a = self.a
        # Both sides mine until each has enough blocks of its own.
        need = a.partition_blocks
        fork = None
        deadline = time.time() + a.partition_timeout
        last_print = 0.0
        own_a = own_b = 0
        while time.time() < deadline:
            infos = self.infos([1, 2, 3, 4])
            if all(infos.values()):
                if fork is None and infos[1]["tip"] != infos[3]["tip"]:
                    top = min(infos[1]["height"], infos[3]["height"])
                    f = self.fork_height(1, 3, top)
                    # Only once both sides are past it is it the fork point.
                    if infos[1]["height"] > f and infos[3]["height"] > f:
                        fork = f
                if fork is not None:
                    own_a = infos[1]["height"] - fork
                    own_b = infos[3]["height"] - fork
                    if own_a >= need and own_b >= need:
                        break
                if time.time() - last_print > 30:
                    last_print = time.time()
                    self.note("partitioned: " + ", ".join(
                        f"node{i}@{x['height']} peers={x['peers']}" for i, x in infos.items())
                        + (f"; fork at {fork}, own blocks A={own_a} B={own_b}" if fork is not None else ""))
            time.sleep(2)
        self.check(f"both sides mined at least {need} blocks of their own while partitioned",
                   fork is not None and own_a >= need and own_b >= need,
                   f"last common block at height {fork}; side A (node1, node2) +{own_a}, "
                   f"side B (node3, node4) +{own_b}; partitioned for {time.time() - t_part:.0f} s")

        # 4. Freeze both sides, record tips and work, heal.
        code_a, took_a = self.stop_container(MINER_A, 10)
        code_b, took_b = self.stop_container(MINER_B, 10)
        self.note(f"miners stopped with `docker stop`: first exit {code_a} in {took_a:.1f} s, "
                  f"second exit {code_b} in {took_b:.1f} s")
        # Connections that crossed the cut go silent rather than closing; a
        # node notices only after its ping interval (60 s) and ping timeout
        # (20 s), and until then two nodes of one side may know each other
        # only through such a connection. Under the difficulty rule of
        # decision 0004 a side mines its blocks in seconds, so the wait runs
        # from the cut and covers those 80 s, and at least 60 s from here.
        settle = max(60.0, 120.0 - (time.time() - t_part))
        ok_a, d_a, _ = self.wait_agree([1, 2], settle)
        ok_b, d_b, _ = self.wait_agree([3, 4], settle)
        infos = self.infos([1, 2, 3, 4])
        tip_a, tip_b = infos[1], infos[3]
        self.check("side A agrees within itself (node1, node2)", ok_a, d_a)
        self.check("side B agrees within itself (node3, node4)", ok_b, d_b)
        work_a = int(self.header(1, tip_a["tip"])["work"])
        work_b = int(self.header(3, tip_b["tip"])["work"])
        self.check("the two sides have different tips", tip_a["tip"] != tip_b["tip"],
                   f"A {tip_a['height']}:{tip_a['tip'][:16]} work {work_a}; "
                   f"B {tip_b['height']}:{tip_b['tip'][:16]} work {work_b}")
        self.check("the two sides have different total work", work_a != work_b,
                   f"A {work_a}, B {work_b}")
        peers = {i: x["peers"] for i, x in infos.items()}
        self.note("peers while partitioned: " + ", ".join(f"node{i}: {v}" for i, v in peers.items()))
        heavy, heavy_tip, light_tip = ("B", tip_b, tip_a) if work_b > work_a else ("A", tip_a, tip_b)
        losers = [1, 2] if heavy == "B" else [3, 4]
        depth = light_tip["height"] - (fork or 0)
        self.facts.update(fork_height=fork, tip_a=tip_a["tip"], tip_b=tip_b["tip"],
                          height_a=tip_a["height"], height_b=tip_b["height"],
                          work_a=str(work_a), work_b=str(work_b), heavier=heavy)

        t_heal, t_connected = self.reconnect()

        # One poller per node, so that a slow `docker exec` for one node does
        # not delay seeing another. What is recorded is the time of the first
        # poll that saw the heavier tip: an upper bound, coarse by the time one
        # `docker exec` takes (printed below).
        reached: dict[int, float] = {}
        polls: dict[int, int] = {}
        deadline = t_connected + a.heal_timeout

        def watch(i: int) -> None:
            n = 0
            while time.time() < deadline:
                x = self.info(i)
                n += 1
                if x and x["tip"] == heavy_tip["tip"]:
                    reached[i] = time.time() - t_connected
                    polls[i] = n
                    return
                time.sleep(0.1)

        futs = [self.pool.submit(watch, i) for i in (1, 2, 3, 4)]
        # Meanwhile: Docker's own time of the two connects (the same clock as
        # the containers' log timestamps), for the measurement from the logs.
        connect_ns = self.connect_event_ns(t_heal, [NODES[3], NODES[4]])
        for f in futs:
            f.result()
        t_all = time.time() - t_connected
        infos = self.infos([1, 2, 3, 4])
        tips = {x["tip"] for x in infos.values() if x}
        self.check("after the heal all four nodes are on one tip", len(tips) == 1 and all(infos.values()),
                   ", ".join(f"node{i}@{x['height']}:{x['tip'][:12]}" for i, x in infos.items() if x))
        self.check("that tip is the tip of the side with more work",
                   tips == {heavy_tip["tip"]},
                   f"side {heavy} ({heavy_tip['height']}:{heavy_tip['tip'][:16]}); nodes "
                   f"{losers} abandoned {depth} blocks of their own")
        self.check("convergence time measured by polling", len(reached) == 4,
                   "first poll that saw the heavier tip, seconds after the second `docker network connect` "
                   "returned: " + ", ".join(f"node{i} {reached[i]:.1f} (poll {polls[i]})" for i in sorted(reached))
                   + f"; all four within {t_all:.1f} s (the two connects took {t_connected - t_heal:.1f} s)")
        self.facts["heal_seconds_polled"] = {f"node{i}": round(v, 2) for i, v in reached.items()}
        # The same from the nodes' own logs: when each node of the losing side
        # logged its reorganization, against Docker's time of the connect.
        from_logs = {}
        for i in losers:
            p = docker("logs", "--timestamps", "--since", str(int(t_heal) - 30), NODES[i])
            for ln in (p.stdout + p.stderr).splitlines():
                if "reorganized chain" in ln:
                    ts = parse_ns(ln.split(" ", 1)[0])
                    if ts is not None and connect_ns is not None and ts >= connect_ns:
                        from_logs[i] = ((ts - connect_ns) / 1e9, ln.split("INFO", 1)[-1].strip())
                        break
        self.check("convergence time measured from the nodes' logs",
                   connect_ns is not None and len(from_logs) == len(losers),
                   "reorganization logged, seconds after Docker's time of the second connect: "
                   + ", ".join(f"node{i} {v[0]:.2f} ({v[1]})" for i, v in sorted(from_logs.items())))
        self.facts["heal_seconds_from_logs"] = {f"node{i}": round(v[0], 3) for i, v in from_logs.items()}
        for i in (1, 2, 3, 4):
            ok, d = self.supply(i)
            self.check(f"supply invariant on node{i} after the reorganization", ok, d)
        # The losing side's old tip is still known as a header but is not the main chain.
        old = self.header(losers[0], light_tip["height"])
        self.check("the abandoned blocks are no longer the main chain on the nodes that mined them",
                   bool(old) and old["hash"] != light_tip["tip"],
                   f"node{losers[0]} height {light_tip['height']}: now {old['hash'][:16] if old else None}, "
                   f"was {light_tip['tip'][:16]}")

        # 5. Hard kill of node2 while a miner runs. The chain now carries the
        # difficulty of the stronger side, so the miner gets that many threads.
        self.start_miner(MINER_C, 1, self.addr_a, a.threads_after)
        base = self.info(1)["height"]
        ok = self.wait_height(1, base + 1, 1800)
        self.check("mining resumes on the healed network", ok, f"node1 at {self.info(1)['height']}")
        kills = []
        for n in range(1, a.kills + 1):
            h0 = self.info(1)["height"]
            # Wait for the next block, then kill at once: node2 is then most
            # likely in the middle of taking that block in. Whether a write
            # was in flight at that instant is not known.
            inf = None
            deadline = time.time() + 1800
            while time.time() < deadline:
                inf = self.info(1)
                if inf and inf["height"] > h0:
                    break
                time.sleep(0.05)
            t_kill = time.time()
            docker("kill", NODES[2], check=True)
            killed_at = inf["height"] if inf else h0
            state = inspect(NODES[2], "status={{.State.Status}} exit={{.State.ExitCode}} oom={{.State.OOMKilled}}")
            before_kill = self.header(1, killed_at)
            # Let the chain move on without it.
            self.wait_height(1, killed_at + a.kill_gap, 1800)
            docker("start", NODES[2], check=True)
            t_up = time.time()
            started_at = inspect(NODES[2], "{{.State.StartedAt}}")
            first = None
            while time.time() - t_up < 60 and first is None:
                first = self.info(2)
                if first is None:
                    time.sleep(0.1)
            t_api = time.time() - t_up
            ok_sup, d_sup = self.supply(2)
            on_main = False
            if first:
                h = self.header(1, first["height"])
                on_main = bool(h) and h["hash"] == first["tip"]
            ok_agree, d_agree, took = self.wait_agree([1, 2], 300)
            log = docker("logs", "--since", started_at, NODES[2])
            lines = (log.stdout + log.stderr).splitlines()
            loaded = [ln for ln in lines if "chain loaded" in ln]
            notes = [ln for ln in lines if "chain database:" in ln]
            errors = [ln for ln in lines if "ERROR" in ln or "panicked" in ln]
            ok = bool(first) and ok_sup and on_main and ok_agree and len(loaded) == 1 and not errors
            self.check(f"hard kill {n}: node2 reopens its database, is consistent and catches up", ok,
                       f"SIGKILL as block {killed_at} ({before_kill['hash'][:12] if before_kill else '?'}) arrived "
                       f"({state}); down for {t_up - t_kill:.0f} s; API back {t_api:.1f} s after `docker start`, "
                       f"first answer height {first['height'] if first else None}, on the main chain: {on_main}; "
                       f"{d_sup}; agrees with node1 {t_api + took:.1f} s after `docker start` ({d_agree}); "
                       f"'chain loaded' lines: {len(loaded)}, database notes: {len(notes)}, "
                       f"error lines: {len(errors)}")
            for ln in notes + loaded:
                self.note(f"node2 after kill {n}: {ln.strip()[:240]}")
            kills.append({"n": n, "killed_at": killed_at, "state": state, "api_seconds": round(t_api, 2),
                          "first_height": first["height"] if first else None,
                          "caught_up_seconds": round(t_api + took, 2),
                          "open_notes": notes, "error_lines": errors[:10]})
        self.facts["kills"] = kills

        # 5b. SIGKILL during start-up and catch-up: node2 is killed, the chain
        # moves on, and then node2 is started and killed again after a short,
        # growing delay, so that the kills land while it opens its database
        # and while it downloads and connects the blocks it missed.
        docker("kill", NODES[2], check=True)
        gone_at = self.info(1)["height"]
        self.wait_height(1, gone_at + max(2, a.kill_gap), 1800)
        lives = []
        for delay in a.startup_kill_delays:
            docker("start", NODES[2], check=True)
            time.sleep(delay)
            docker("kill", NODES[2], check=True)
            started = inspect(NODES[2], "{{.State.StartedAt}}")
            finished = inspect(NODES[2], "{{.State.FinishedAt}}")
            s_ns, f_ns = parse_ns(started), parse_ns(finished)
            lived = (f_ns - s_ns) / 1e9 if s_ns and f_ns else float("nan")
            log = docker("logs", "--since", started, NODES[2])
            lines = (log.stdout + log.stderr).splitlines()
            loaded = [ln for ln in lines if "chain loaded" in ln]
            height = loaded[0].split("height=", 1)[1].split()[0] if loaded else None
            lives.append({"delay": delay, "lived_seconds": round(lived, 3),
                          "database_opened_at_height": height,
                          "api_ready": any(ln.startswith("qubiqoind ready") for ln in lines),
                          "open_notes": [ln for ln in lines if "chain database:" in ln]})
        self.note("node2 killed during start-up: " + "; ".join(
            f"lived {x['lived_seconds']} s, "
            + (f"had opened its database at height {x['database_opened_at_height']}"
               if x["database_opened_at_height"] is not None else "killed before the database was open")
            + (", API was up" if x["api_ready"] else "") for x in lives))
        docker("start", NODES[2], check=True)
        t_up = time.time()
        started_at = inspect(NODES[2], "{{.State.StartedAt}}")
        first = None
        while time.time() - t_up < 60 and first is None:
            first = self.info(2)
            if first is None:
                time.sleep(0.1)
        ok_sup, d_sup = self.supply(2)
        on_main = False
        if first:
            h = self.header(1, first["height"])
            on_main = bool(h) and h["hash"] == first["tip"]
        ok_agree, d_agree, took = self.wait_agree([1, 2], 300)
        log = docker("logs", "--since", started_at, NODES[2])
        lines = (log.stdout + log.stderr).splitlines()
        notes = [ln for ln in lines if "chain database:" in ln]
        errors = [ln for ln in lines if "ERROR" in ln or "panicked" in ln]
        self.check(f"node2 survives {len(lives)} more SIGKILLs during start-up and catch-up",
                   bool(first) and ok_sup and on_main and ok_agree and not errors,
                   f"it had missed blocks from height {gone_at}; lifetimes "
                   + ", ".join(f"{x['lived_seconds']} s" for x in lives)
                   + f"; then: first answer height {first['height'] if first else None}, on the main chain: "
                   f"{on_main}; {d_sup}; agrees with node1 {time.time() - t_up:.1f} s after the last "
                   f"`docker start` ({d_agree}); database notes: {len(notes)}, error lines: {len(errors)}")
        for ln in notes:
            self.note(f"node2 after the start-up kills: {ln.strip()[:240]}")
        self.facts["startup_kills"] = lives

        ok, d, took = self.wait_agree([1, 2, 3, 4], 120)
        self.check("all four agree after the kills", ok, f"{d} (within {took:.1f} s)")

        # 6. Loss of the first node.
        code_m, _ = self.stop_container(MINER_C, 10)
        self_1 = api(NODES[1], "/v1/node/self")
        self.note(f"node1 before it is stopped: local_bans {self_1.get('local_bans') if self_1 else None}")
        code_1, took_1 = self.stop_container(NODES[1], 30)
        self.check("node1 stops cleanly on `docker stop` (SIGTERM)", code_1 == 0,
                   f"exit status {code_1} after {took_1:.1f} s; its miner exit {code_m}")
        self.start_miner(MINER_D, 2, self.addr_a, a.threads_after)
        target = self.info(2)["height"] + a.after_loss_blocks
        ok = self.wait_height(2, target, 1800)
        self.check("mining continues without the first node", ok, f"node2 at {self.info(2)['height']}")
        ok, d, took = self.wait_agree([2, 3, 4], 120)
        self.check("survivors agree", ok, f"{d} (within {took:.1f} s)")
        docker("volume", "create", VOLUME5, check=True)
        t5 = time.time()
        docker("run", "-d", "--name", NODES[5], "--hostname", "node5", "--network", NET,
               "--network-alias", "node5", "--cpus", "2", "--memory", "1g", *HARDEN,
               "-v", f"{VOLUME5}:/var/lib/qubiqoin", self.image,
               "--network", "devnet", "--no-seeds", "--allow-private-peers",
               "--peer", "node3:42333", check=True)
        t_api = self.wait_api(5, 60)
        ok, d, took = self.wait_agree([2, 3, 4, 5], 600)
        self.check("a new node given only node3's address syncs the whole chain", ok and t_api is not None,
                   f"{d}; {time.time() - t5:.1f} s after `docker run`")
        for i in (2, 3, 4, 5):
            ok, d = self.supply(i)
            self.check(f"supply invariant on node{i} after churn", ok, d)
        time.sleep(20)
        inf5 = self.info(5)
        self.check("the new node found more peers than the one it was given",
                   bool(inf5) and inf5["peers"] >= 2, f"node5 peers: {inf5['peers'] if inf5 else None}")
        body = json.dumps(api(NODES[2], "/v1/peers"))
        self.note(f"/v1/peers on node2: {body[:300]}")

        # What the nodes' logs and API say about bans and advertised addresses.
        self.log_checks([1, 2, 3, 4, 5], [2, 3, 4, 5])

        # 7. Clean shutdown of everything that is left.
        self.stop_container(MINER_D, 10)
        self.stop_all([2, 3, 4, 5], range(1, 6))

    def stop_all(self, running, volumes) -> None:
        """`docker stop` on every node still running; exit status 0; peer books."""
        codes = {}
        for i in running:
            code, took = self.stop_container(NODES[i], 30)
            codes[f"node{i}"] = (code, round(took, 1))
        self.check("every node stops cleanly on `docker stop` (SIGTERM, exit status 0)",
                   all(c == 0 for c, _ in codes.values()),
                   ", ".join(f"{k}: exit {c} in {t} s" for k, (c, t) in codes.items()))
        books = {}
        for i in volumes:
            p = docker("run", "--rm", "--network", "none", "--entrypoint", "ls",
                       "-v", f"{PREFIX}-node{i}:/d:ro", self.image, "-1", "/d")
            books[i] = sorted(p.stdout.split())
        self.check("peer book written on every volume",
                   all("peers.dat" in v for v in books.values()),
                   f"node1 volume: {books[1]}")
        self.facts["stop"] = {k: {"exit": c, "seconds": t} for k, (c, t) in codes.items()}

    # -- the long partition ----------------------------------------------------

    def side_tip(self, ids: list[int]) -> tuple[bool, dict, int]:
        """A side that has stopped mining: do its nodes agree, on which tip, with how much work."""
        ok, _, _ = self.wait_agree(ids, 120)
        tip = self.info(ids[0])
        hdr = self.header(ids[0], tip["tip"])
        return ok, tip, int(hdr["work"])

    def long_partition(self) -> None:
        """A long partition, as it happened by accident on 2026-12-04.

        The first blocks are mined slowly (a miner on --warmup-cpus of a CPU),
        so that the partition comes while difficulty is still low, as it was
        in the accident. Then node3 and node4 are cut off and each side gets
        a miner. Their side (the lighter one) mines --light-blocks blocks of
        its own, and a few more if needed until its tip is more than
        --min-difficulty-ratio times as difficult as the first block after
        the fork; then its miner stops. The other side (node1, node2) keeps
        mining until it is --ahead-blocks blocks higher. Then node3 and node4
        are connected again and every node must be on the heavier side's tip
        within --converge-timeout seconds, with its supply invariant holding
        and without having banned anyone. After that, mining resumes and all
        four must follow the new blocks.

        At one block a minute this takes about (ahead + 25) minutes.
        """
        a = self.a
        self.addresses()
        self.cleanup()
        self.start_network()
        before, t_part = self.partition()
        # Until here the compose file's miner ran on a fraction of one CPU, so
        # the chain is short and its difficulty low. Now each side gets a real
        # miner: the difficulty of both sides climbs far above the fork's.
        self.stop_container(MINER_A, 10)
        self.start_miner(MINER_C, 1, self.addr_a, a.threads_a)
        self.start_miner(MINER_B, 3, self.addr_b, a.threads_b)
        self.note(f"partition at height about {before['height']} (difficulty {before['difficulty']}; the "
                  f"warm-up miner had {a.warmup_cpus} CPU); the lighter side's miner ({a.threads_b} threads) "
                  f"started on node3, the heavier side's ({a.threads_a} threads) on node1")

        # The lighter side mines its blocks, then its miner stops.
        fork = None
        own_b = 0
        deadline = time.time() + a.partition_timeout
        last_print = 0.0
        while time.time() < deadline:
            infos = self.infos([1, 2, 3, 4])
            if all(infos.values()):
                if fork is None and infos[1]["tip"] != infos[3]["tip"]:
                    top = min(infos[1]["height"], infos[3]["height"])
                    f = self.fork_height(1, 3, top)
                    if infos[1]["height"] > f and infos[3]["height"] > f:
                        fork = f
                if fork is not None:
                    own_b = infos[3]["height"] - fork
                    if own_b >= a.light_blocks:
                        # Enough blocks. Is the lighter side's tip also hard enough,
                        # compared with the first block after the fork (see below)?
                        first = self.header(3, fork + 1)
                        ratio = int(infos[3]["difficulty"]) / int(first["difficulty"]) if first else 0.0
                        if ratio > a.min_difficulty_ratio or own_b >= a.light_blocks + 12:
                            break
                if time.time() - last_print > 60:
                    last_print = time.time()
                    self.note("partitioned: " + ", ".join(
                        f"node{i}@{x['height']} peers={x['peers']}" for i, x in infos.items())
                        + (f"; fork at {fork}, lighter side +{own_b}" if fork is not None else ""))
            time.sleep(2)
        code_b, _ = self.stop_container(MINER_B, 10)
        ok_b, tip_b, work_b = self.side_tip([3, 4])
        own_b = tip_b["height"] - (fork or 0)
        self.check(f"the lighter side mined about {a.light_blocks} blocks of its own and stopped",
                   fork is not None and ok_b and own_b >= a.light_blocks,
                   f"last common block at height {fork}; node3 and node4 at {tip_b['height']} (+{own_b}), "
                   f"tip {tip_b['tip'][:16]}, work {work_b}; its miner ended with status {code_b}, "
                   f"{time.time() - t_part:.0f} s after the partition")
        # The condition of the accident. There the fork was at height 21, during
        # the steep rise of difficulty at the start of a chain, and the lighter
        # side's tip (difficulty 86,375,519) was 55 times as difficult as the
        # first block after the fork (1,555,339). The node keeps a side-branch
        # block only if its difficulty is at least 1/16 of its own tip's
        # (crates/qubiqoin-store/src/chain.rs, SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR),
        # so the lighter side refused the first block of the heavier chain and
        # could never follow it. A run that does not meet this condition does
        # not test what went wrong, so the condition is a check of its own.
        first_a = self.header(1, (fork or 0) + 1)
        first_d = int(first_a["difficulty"]) if first_a else 0
        ratio = int(tip_b["difficulty"]) / first_d if first_d else 0.0
        self.facts.update(first_block_after_fork_difficulty=str(first_d),
                          light_tip_difficulty=tip_b["difficulty"], difficulty_ratio=round(ratio, 2))
        if a.min_difficulty_ratio > 0:
            self.check(f"scenario condition, as in the accident: the lighter side's tip is more than "
                       f"{a.min_difficulty_ratio:g} times as difficult as the first block after the fork",
                       ratio > a.min_difficulty_ratio,
                       f"lighter tip difficulty {tip_b['difficulty']}; the heavier chain's block "
                       f"{(fork or 0) + 1} has difficulty {first_d}; ratio {ratio:.1f}")
        else:
            self.note(f"difficulty of the lighter tip {tip_b['difficulty']}, of the heavier chain's block "
                      f"{(fork or 0) + 1}: {first_d}; ratio {ratio:.1f} (no condition asked)")

        # The heavier side keeps mining until it is far enough ahead.
        target = tip_b["height"] + a.ahead_blocks
        t_wait = time.time()
        deadline = t_wait + a.ahead_timeout
        last_print = 0.0
        while time.time() < deadline:
            x = self.info(1)
            if x and x["height"] >= target:
                break
            if time.time() - last_print > 600:
                last_print = time.time()
                infos = self.infos([1, 2, 3, 4])
                self.note("partitioned: " + ", ".join(
                    f"node{i}@{y['height']} peers={y['peers']}" for i, y in infos.items() if y)
                    + f"; the heavier side needs height {target}"
                    + (f", difficulty {infos[1]['difficulty']}" if infos[1] else ""))
            time.sleep(10)
        if a.keep_mining:
            ok_a, tip_a = True, self.info(1)
            work_a = int(self.header(1, tip_a["tip"])["work"])
        else:
            code_a, _ = self.stop_container(MINER_C, 10)
            self.note(f"the heavier side's miner stopped before the reconnection (status {code_a})")
            ok_a, tip_a, work_a = self.side_tip([1, 2])
        infos = self.infos([3, 4])
        still_b = all(x and x["tip"] == tip_b["tip"] for x in infos.values())
        self.check(f"the heavier side is at least {a.ahead_blocks} blocks ahead",
                   ok_a and tip_a["height"] >= target and work_a > work_b and still_b,
                   f"node1 and node2 at {tip_a['height']} ({tip_a['height'] - tip_b['height']} ahead), tip "
                   f"{tip_a['tip'][:16]}, work {work_a}, difficulty {tip_a['difficulty']}; node3 and node4 "
                   f"still at {tip_b['height']}, work {work_b}, difficulty {tip_b['difficulty']}; "
                   f"partitioned for {time.time() - t_part:.0f} s")
        self.facts.update(fork_height=fork, light_tip=tip_b["tip"], light_height=tip_b["height"],
                          light_work=str(work_b), heavy_tip=tip_a["tip"], heavy_height=tip_a["height"],
                          heavy_work=str(work_a))

        # Reconnect. Every node must reach the heavier tip within the limit.
        t_heal, t_connected = self.reconnect()
        limit = a.converge_timeout
        reached: dict[int, float] = {}
        if a.keep_mining:
            ok, d, took = self.wait_agree([1, 2, 3, 4], limit)
            converged = ok
            detail = f"{d}; {took:.1f} s after the reconnection (the heavier side kept mining)"
        else:
            deadline = t_connected + limit

            def watch(i: int) -> None:
                while time.time() < deadline:
                    x = self.info(i)
                    if x and x["tip"] == tip_a["tip"]:
                        reached[i] = time.time() - t_connected
                        return
                    time.sleep(0.5)

            for f in [self.pool.submit(watch, i) for i in (1, 2, 3, 4)]:
                f.result()
            converged = len(reached) == 4
            infos = self.infos([1, 2, 3, 4])
            detail = ("seconds after the reconnection: "
                      + ", ".join(f"node{i} {reached[i]:.1f}" if i in reached else f"node{i} NOT within {limit:.0f}"
                                  for i in (1, 2, 3, 4))
                      + "; now " + ", ".join(
                          f"node{i}@{x['height']}:{x['tip'][:12]} peers={x['peers']} synced={x['synced']} "
                          f"best_peer_height={x['best_peer_height']}" for i, x in infos.items() if x))
        self.check(f"after the reconnection all four nodes are on the heavier tip within {limit:.0f} s",
                   converged, detail)
        self.facts["converged"] = converged
        self.facts["converge_seconds"] = {f"node{i}": round(v, 1) for i, v in reached.items()}
        for i in (1, 2, 3, 4):
            ok, d = self.supply(i)
            s = self.info(i)
            on_heavy = bool(s) and (a.keep_mining or s["tip"] == tip_a["tip"])
            self.check(f"supply invariant on node{i}, at the heavier tip", ok and on_heavy,
                       d + ("" if on_heavy else f"; but node{i} is not on the heavier tip"))
        if not converged:
            # What the lighter side knows of the heavier chain: its first block
            # after the fork, by hash, asked of a node that did not follow.
            first = self.header(1, (fork or 0) + 1)
            if first:
                known = self.header(3, first["hash"])
                self.note(f"node3 {'has' if known else 'does NOT have'} the heavier chain's first block after "
                          f"the fork (height {(fork or 0) + 1}, {first['hash'][:16]}, difficulty "
                          f"{first['difficulty']}); node3's own tip has difficulty {tip_b['difficulty']}")

        # Mining resumes on the heavier side: everyone must follow new blocks.
        if a.keep_mining:
            base = self.info(1)["height"]
        else:
            self.start_miner(MINER_D, 1, self.addr_a, a.threads_a)
            base = tip_a["height"]
        ok_new = self.wait_height(1, base + a.after_loss_blocks, 3600)
        ok, d, took = self.wait_agree([1, 2, 3, 4], a.resume_timeout)
        self.check(f"with the heavier side mining again, all four follow {a.after_loss_blocks} new blocks "
                   f"within {a.resume_timeout:.0f} s",
                   ok_new and ok, f"{d}" + (f" ({took:.1f} s after block {base + a.after_loss_blocks})" if ok else ""))
        self.stop_container(MINER_C if a.keep_mining else MINER_D, 10)
        for i in (1, 2, 3, 4):
            s = api(NODES[i], "/v1/node/self")
            x = self.info(i)
            if s and x:
                self.note(f"node{i}: height {x['height']}, peers {x['peers']}, state {s.get('state')}, "
                          f"local_bans {s.get('local_bans')}, partition_suspected_since "
                          f"{s.get('partition_suspected_since')}")
        self.log_checks([1, 2, 3, 4], [1, 2, 3, 4])
        self.stop_all([1, 2, 3, 4], range(1, 5))

    # -- the timed soak with chaos ---------------------------------------------

    def soak_ids(self) -> list[int]:
        return list(range(1, self.a.soak_nodes + 1))

    def soak_miner(self, node: int) -> str:
        return f"{PREFIX}-miner{node}"

    def soak_containers(self) -> list[str]:
        return ([NODES[i] for i in self.soak_ids()] + [self.soak_miner(i) for i in self.a.soak_miner_nodes]
                + [f"{PREFIX}-miner-w"])

    def soak_cleanup(self) -> None:
        """Removes exactly what the soak creates, by name."""
        for name in self.soak_containers():
            docker("rm", "-f", "-v", name, timeout=120)
        for i in self.soak_ids():
            docker("volume", "rm", f"{PREFIX}-node{i}")
        docker("network", "rm", ISLAND)
        docker("network", "rm", NET)

    def soak_run_node(self, i: int, image: str | None = None) -> None:
        a = self.a
        peers = [] if i == 1 else ["--peer", "node1:42333"] + ([] if i == 2 else ["--peer", f"node{i - 1}:42333"])
        docker("run", "-d", "--name", NODES[i], "--hostname", f"node{i}", "--network", NET,
               "--network-alias", f"node{i}", "--cpus", str(a.node_cpus), "--memory", a.node_memory,
               "--stop-timeout", "30", *HARDEN, "-v", f"{PREFIX}-node{i}:/var/lib/qubiqoin",
               image or self.image, "--network", "devnet", "--no-seeds", "--allow-private-peers", *peers,
               check=True)

    def soak_restart_miner(self, node: int) -> None:
        """A miner shares its node's network namespace, so it is started anew
        whenever its node was (re)started."""
        self.start_miner(self.soak_miner(node), node, self.addr_a if node != 5 else self.addr_b,
                         self.a.miner_threads)

    def soak_cut(self, ids: list[int]) -> None:
        for i in ids:
            docker("network", "connect", "--alias", f"node{i}", ISLAND, NODES[i], check=True)
        for i in ids:
            docker("network", "disconnect", NET, NODES[i], check=True)

    def soak_heal(self, ids: list[int]) -> None:
        for i in ids:
            docker("network", "connect", "--alias", f"node{i}", NET, NODES[i], check=True)
        for i in ids:
            docker("network", "disconnect", ISLAND, NODES[i])

    def soak_event(self, text: str) -> None:
        self.events.append({"t": round(time.time() - self.t_start, 1), "event": text})
        self.note("chaos: " + text)

    def soak_measure(self) -> dict:
        """Memory of every container and disk use of every node's data folder."""
        p = docker("stats", "--no-stream", "--format", "{{.Name}}\t{{.MemUsage}}\t{{.CPUPerc}}",
                   *[c for c in self.soak_containers() if inspect(c, "{{.State.Running}}") == "true"],
                   timeout=120)
        mem = {}
        for ln in p.stdout.splitlines():
            parts = ln.split("\t")
            if len(parts) == 3:
                mem[parts[0].replace(PREFIX + "-", "")] = {"mem": parts[1].split(" / ")[0], "cpu": parts[2]}
        disk = {}
        for i in self.soak_ids():
            d = docker("exec", NODES[i], "du", "-sk", "/var/lib/qubiqoin", timeout=60)
            disk[f"node{i}"] = int(d.stdout.split()[0]) if d.returncode == 0 and d.stdout.split() else None
        return {"mem": mem, "disk_kib": disk}

    def soak_logs_since(self, i: int, since: float) -> list[str]:
        p = docker("logs", "--since", str(int(since)), NODES[i], timeout=300)
        return (p.stdout + p.stderr).splitlines()

    def soak_check(self, n: int) -> None:
        """The periodic check: one tip everywhere, the supply invariant on
        every node, nobody banned, no error or panic logged since the last
        check; memory and disk recorded."""
        ids = self.soak_ids()
        since = self.last_check
        self.last_check = t_check = time.time()
        ok_agree, d_agree, took = self.wait_agree(ids, self.a.agree_timeout)
        sup = {i: self.supply(i) for i in ids}
        selves = {i: api(NODES[i], "/v1/node/self") for i in ids}
        bans = {i: (s.get("local_bans") if s else None) for i, s in selves.items()}
        errors: dict[int, list[str]] = {}
        ban_lines: dict[int, list[str]] = {}
        warns: dict[int, int] = {}
        for i in ids:
            lines = self.soak_logs_since(i, since)
            errors[i] = [ln.strip()[:240] for ln in lines if "ERROR" in ln or "panicked" in ln]
            ban_lines[i] = [ln.strip()[:240] for ln in lines if "locally banned peer" in ln]
            warns[i] = sum(1 for ln in lines if "WARN" in ln)
        meas = self.soak_measure()
        infos = self.infos(ids)
        row = {
            "check": n, "t": round(time.time() - self.t_start, 1),
            "utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "agree": ok_agree, "agree_detail": d_agree, "agree_seconds": round(took, 1),
            "heights": {f"node{i}": (x["height"] if x else None) for i, x in infos.items()},
            "peers": {f"node{i}": (x["peers"] if x else None) for i, x in infos.items()},
            "difficulty": infos[1]["difficulty"] if infos.get(1) else None,
            "supply_ok": {f"node{i}": v[0] for i, v in sup.items()},
            "supply": sup[1][1],
            "local_bans": {f"node{i}": v for i, v in bans.items()},
            "ban_log_lines": sum(len(v) for v in ban_lines.values()),
            "error_lines": {f"node{i}": len(v) for i, v in errors.items()},
            "warn_lines": {f"node{i}": v for i, v in warns.items()},
            **meas,
            "check_seconds": round(time.time() - t_check, 1),
        }
        with open(self.a.work / "timeseries.jsonl", "a", encoding="utf-8") as f:
            f.write(json.dumps(row) + "\n")
        self.series.append(row)
        self.check(f"soak check {n}: all {len(ids)} nodes agree on the tip", ok_agree, f"{d_agree} (within {took:.1f} s)")
        self.check(f"soak check {n}: supply invariant on every node", all(v[0] for v in sup.values()),
                   "; ".join(f"node{i}: {v[1]}" for i, v in sup.items() if not v[0]) or sup[1][1])
        self.check(f"soak check {n}: no honest peer banned", all(v == 0 for v in bans.values())
                   and not any(ban_lines.values()),
                   "local_bans " + ", ".join(f"node{i}: {v}" for i, v in bans.items())
                   + "; " + "; ".join(f"node{i}: {v[0]}" for i, v in ban_lines.items() if v))
        self.check(f"soak check {n}: no ERROR or panic logged since the last check",
                   not any(errors.values()),
                   "; ".join(f"node{i}: {len(v)}, first: {v[0]}" for i, v in errors.items() if v) or "none")
        self.note(f"check {n}: mem " + ", ".join(f"{k} {v['mem']}" for k, v in sorted(meas["mem"].items()))
                  + "; disk KiB " + ", ".join(f"{k} {v}" for k, v in meas["disk_kib"].items()))

    def soak_long_partition(self) -> None:
        """The long partition at the start of the chain, while difficulty is
        low: the island mines until its tip is more than
        --min-difficulty-ratio times as difficult as the first block of the
        heavier chain after the fork (the condition of rule A's 1/16 side
        branch limit, which needs about --light-blocks blocks under the
        3600/3540 per-block bound), then the network heals with every miner
        still running and every node must reach the heavier chain."""
        a = self.a
        island = a.soak_island
        main = [i for i in self.soak_ids() if i not in island]
        self.start_miner(f"{PREFIX}-miner-w", 1, self.addr_a, 1, cpus=a.warmup_cpus)
        ok = self.wait_height(1, a.blocks, 1800)
        self.check(f"warm-up: {a.blocks} blocks at low difficulty", ok, f"node1 at {self.info(1)['height']}")
        self.stop_container(f"{PREFIX}-miner-w", 10)
        docker("rm", "-f", f"{PREFIX}-miner-w")
        ok, d, _ = self.wait_agree(self.soak_ids(), 120)
        self.check("all nodes agree before the long partition", ok, d)
        t_part = time.time()
        self.soak_cut(island)
        self.soak_event(f"long partition: nodes {island} cut off at height {self.info(1)['height']}")
        for m in a.soak_miner_nodes:
            self.soak_restart_miner(m)
        fork = None
        ratio = 0.0
        first_d = 0
        work_main = work_isl = 0
        deadline = t_part + a.partition_timeout
        last_print = 0.0
        while time.time() < deadline:
            infos = self.infos([main[0], island[0]])
            x, y = infos[main[0]], infos[island[0]]
            if x and y:
                if fork is None and x["tip"] != y["tip"]:
                    f = self.fork_height(main[0], island[0], min(x["height"], y["height"]))
                    if x["height"] > f and y["height"] > f:
                        fork = f
                if fork is not None:
                    first = self.header(main[0], fork + 1)
                    first_d = int(first["difficulty"]) if first else 0
                    ratio = int(y["difficulty"]) / first_d if first_d else 0.0
                    hx, hy = self.header(main[0], x["tip"]), self.header(island[0], y["tip"])
                    work_main = int(hx["work"]) if hx else 0
                    work_isl = int(hy["work"]) if hy else 0
                    own = y["height"] - fork
                    if (own >= a.light_blocks and ratio > a.min_difficulty_ratio and work_main > work_isl
                            and time.time() - t_part >= 60 * a.long_partition_minutes):
                        break
                if time.time() - last_print > 120:
                    last_print = time.time()
                    self.note(f"long partition: main node{main[0]}@{x['height']}, island node{island[0]}@{y['height']}"
                              f", fork {fork}, ratio {ratio:.1f}, work main {work_main} island {work_isl}")
            time.sleep(5)
        infos = self.infos(self.soak_ids())
        tip_main, tip_isl = infos[main[0]], infos[island[0]]
        self.check(f"rule A condition: the island's tip is more than {a.min_difficulty_ratio:g} times as difficult "
                   "as the heavier chain's first block after the fork", ratio > a.min_difficulty_ratio,
                   f"fork at {fork}; island tip {tip_isl['height']} difficulty {tip_isl['difficulty']}; "
                   f"heavier chain's block {(fork or 0) + 1} difficulty {first_d}; ratio {ratio:.1f}; "
                   f"island +{tip_isl['height'] - (fork or 0)} blocks")
        self.check("the main side has more work than the island", work_main > work_isl,
                   f"main {tip_main['height']} work {work_main}; island {tip_isl['height']} work {work_isl}; "
                   f"partitioned {time.time() - t_part:.0f} s")
        self.facts["long_partition"] = {"fork": fork, "ratio": round(ratio, 1), "first_difficulty": first_d,
                                        "island_tip": tip_isl, "main_tip": tip_main,
                                        "seconds": round(time.time() - t_part)}
        t_heal = time.time()
        self.soak_heal(island)
        self.soak_event(f"long partition healed after {t_heal - t_part:.0f} s")
        ok, d, took = self.wait_agree(self.soak_ids(), a.converge_timeout)
        old = self.header(island[0], tip_isl["height"])
        self.check(f"after the long partition all {len(self.soak_ids())} nodes agree within "
                   f"{a.converge_timeout:.0f} s, on the heavier chain", ok and bool(old)
                   and old["hash"] != tip_isl["tip"], f"{d}; {took:.1f} s after the heal; island's old tip "
                   f"{tip_isl['tip'][:16]} at {tip_isl['height']} is now {old['hash'][:16] if old else None}")
        for i in self.soak_ids():
            ok, d = self.supply(i)
            self.check(f"supply invariant on node{i} after the long partition", ok, d)

    def soak_chaos(self, cycle: int, mid_done: bool) -> bool:
        """One chaos event, finished well before the next check."""
        a = self.a
        rng = self.rng
        ids = self.soak_ids()
        if not mid_done and time.time() - self.t_start >= a.soak_hours * 3600 / 2:
            # The mid-run binary restart: node2's container is replaced by a
            # new one from a second tag of the image, on the same volume.
            i = 2
            code, took = self.stop_container(NODES[i], 30)
            p = docker("logs", "--timestamps", NODES[i], timeout=300)
            (self.a.work / "logs").mkdir(parents=True, exist_ok=True)
            (self.a.work / "logs" / f"node{i}-before-binary-restart.log").write_text(p.stdout + p.stderr,
                                                                                    encoding="utf-8")
            docker("rm", NODES[i], check=True)
            docker("tag", self.image, a.restart_image, check=True)
            self.soak_run_node(i, a.restart_image)
            t_api = self.wait_api(i, 120)
            self.soak_event(f"binary restart of node{i}: stopped with exit {code} in {took:.1f} s, container "
                            f"recreated from {a.restart_image} on the same volume, API back after {t_api}")
            self.check("mid-run binary restart: node2 stops cleanly and comes back", code == 0 and t_api is not None,
                       f"exit {code}, API after {t_api}")
            return True
        kind = rng.choices(["kill", "stop", "partition", "miner"], weights=[3, 2, 3, 2])[0]
        if kind in ("kill", "stop"):
            i = rng.choice(ids)
            down = rng.randint(30, 120)
            if kind == "kill":
                docker("kill", NODES[i], check=True)
                how = "SIGKILL"
            else:
                code, took = self.stop_container(NODES[i], 30)
                how = f"docker stop (exit {code} in {took:.1f} s)"
                if code != 0:
                    self.check(f"node{i} stops cleanly on docker stop", False, how)
            time.sleep(down)
            docker("start", NODES[i], check=True)
            t_api = self.wait_api(i, 120)
            if i in a.soak_miner_nodes:
                self.soak_restart_miner(i)
            self.soak_event(f"node{i}: {how}, down {down} s, API back after {t_api}")
        elif kind == "partition":
            k = rng.choice([1, 2, 2, 3])
            cut = sorted(rng.sample(ids, k))
            dur = rng.randint(120, 300)
            self.soak_cut(cut)
            time.sleep(dur)
            self.soak_heal(cut)
            self.soak_event(f"partition of nodes {cut} for {dur} s, healed")
        else:
            m = rng.choice(a.soak_miner_nodes)
            code, _ = self.stop_container(self.soak_miner(m), 10)
            time.sleep(rng.randint(10, 60))
            self.soak_restart_miner(m)
            self.soak_event(f"miner on node{m} restarted (exit {code})")
        return mid_done

    def soak(self) -> None:
        import random
        a = self.a
        global NODES
        NODES = {i: f"{PREFIX}-node{i}" for i in range(1, a.soak_nodes + 1)}
        self.rng = random.Random(a.chaos_seed)
        self.events: list[dict] = []
        self.series: list[dict] = []
        (a.work / "timeseries.jsonl").write_text("", encoding="utf-8")
        self.addresses()
        self.soak_cleanup()
        docker("network", "create", "--internal", NET, check=True)
        docker("network", "create", "--internal", ISLAND, check=True)
        for i in self.soak_ids():
            docker("volume", "create", f"{PREFIX}-node{i}", check=True)
            self.soak_run_node(i)
        for i in self.soak_ids():
            if self.wait_api(i, 120) is None:
                raise RuntimeError(f"node{i} did not answer on its API")
        infos = self.infos(self.soak_ids())
        self.check(f"{a.soak_nodes} nodes answer on devnet with one genesis",
                   all(x and x["network"] == "devnet" for x in infos.values())
                   and len({x["genesis"] for x in infos.values()}) == 1,
                   f"version {infos[1].get('version')}, genesis {infos[1]['genesis'][:16]}")
        cpus = a.soak_nodes * a.node_cpus + len(a.soak_miner_nodes) * a.miner_threads
        self.note(f"CPU limits: {a.soak_nodes} nodes x {a.node_cpus} + {len(a.soak_miner_nodes)} miners x "
                  f"{a.miner_threads} = {cpus:g} CPUs")
        self.last_check = time.time()
        self.soak_long_partition()
        n = 0
        mid_done = False
        end = self.t_start + a.soak_hours * 3600
        while True:
            cycle_start = time.time()
            n += 1
            self.soak_check(n)
            if time.time() + a.check_interval > end:
                break
            mid_done = self.soak_chaos(n, mid_done)
            time.sleep(max(0.0, cycle_start + a.check_interval - time.time()))
        while time.time() < end:
            time.sleep(min(30.0, end - time.time()))
        n += 1
        self.soak_check(n)
        for m in a.soak_miner_nodes:
            self.stop_container(self.soak_miner(m), 10)
        # Whole-run summaries.
        ser = self.series
        self.facts["events"] = self.events
        self.facts["checks"] = len(ser)
        if ser:
            first, last = ser[0], ser[-1]
            self.facts["height_first_last"] = [first["heights"], last["heights"]]
            self.facts["disk_kib_first_last"] = [first["disk_kib"], last["disk_kib"]]
            self.facts["mem_first_last"] = [first["mem"], last["mem"]]
        stop = {}
        for i in self.soak_ids():
            code, took = self.stop_container(NODES[i], 30)
            stop[f"node{i}"] = (code, round(took, 1))
        self.check("every node stops cleanly at the end (SIGTERM, exit status 0)",
                   all(c == 0 for c, _ in stop.values()),
                   ", ".join(f"{k}: exit {c} in {t} s" for k, (c, t) in stop.items()))

    def soak_save_logs(self) -> None:
        """Small evidence: per container the WARN/ERROR lines and the last 100 lines."""
        logs = self.a.work / "logs"
        logs.mkdir(parents=True, exist_ok=True)
        for name in self.soak_containers():
            p = docker("logs", "--timestamps", name, timeout=300)
            if p.returncode != 0:
                continue
            lines = (p.stdout + p.stderr).splitlines()
            keep = [ln for ln in lines if "WARN" in ln or "ERROR" in ln or "panicked" in ln
                    or "reorganized" in ln or "starting, data in" in ln]
            (logs / f"{name}.summary.log").write_text(
                f"total lines {len(lines)}\n--- WARN/ERROR/panic/reorganized/start lines ({len(keep)}) ---\n"
                + "\n".join(keep[-400:]) + "\n--- last 100 lines ---\n" + "\n".join(lines[-100:]) + "\n",
                encoding="utf-8")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--image", default="qubiqoin:0.1.0")
    ap.add_argument("--compose", type=Path, default=REPO / "deploy" / "docker" / "compose.devnet.yml")
    ap.add_argument("--work", type=Path, default=None,
                    help="where logs and result.json go (default: .local/devnet/docker-net, or "
                         "docker-net-long with --long-partition)")
    ap.add_argument("--name-prefix", default=DEFAULT_PREFIX,
                    help="prefix of every container, volume and network of this run; must start with "
                         "qbq-. Give another one to run a second devnet beside the first")
    ap.add_argument("--long-partition", action="store_true",
                    help="run the long-partition scenario instead of the normal run")
    # Under the difficulty rule of consensus section 8.4 a block raises the
    # difficulty by at most 3600/3540, so the lighter side needs about 165
    # fast blocks before its tip is 16 times the first block after the fork.
    ap.add_argument("--light-blocks", type=int, default=170,
                    help="long partition: blocks the lighter side mines before its miner stops")
    ap.add_argument("--ahead-blocks", type=int, default=150,
                    help="long partition: how many blocks higher the heavier side must be at the "
                         "reconnection (about one minute each)")
    ap.add_argument("--ahead-timeout", type=float, default=None,
                    help="long partition: seconds to wait for that lead (default: 180 per block + 3600)")
    ap.add_argument("--converge-timeout", type=float, default=600,
                    help="long partition: seconds all four nodes have to reach the heavier tip "
                         "after the reconnection")
    ap.add_argument("--resume-timeout", type=float, default=300,
                    help="long partition: seconds all four have to agree once mining has resumed")
    ap.add_argument("--keep-mining", action="store_true",
                    help="long partition: do not stop the heavier side's miner for the reconnection")
    ap.add_argument("--warmup-cpus", type=float, default=0.1,
                    help="long partition: CPUs of the miner that builds the first blocks before the "
                         "partition; small, so that the fork lies where difficulty is still low")
    ap.add_argument("--min-difficulty-ratio", type=float, default=16.0,
                    help="long partition: the lighter side keeps mining (up to 12 blocks more) until its "
                         "tip is more than this many times as difficult as the first block after the "
                         "fork, and the run checks that it is; 0 asks for nothing")
    ap.add_argument("--max-advertising-lines", type=int, default=5,
                    help="most `advertising` log lines a node may write in one process lifetime")
    ap.add_argument("--blocks", type=int, default=None,
                    help="blocks before the partition (default 20; 12 with --long-partition, so that "
                         "the fork lies where difficulty is still low)")
    ap.add_argument("--partition-blocks", type=int, default=15, help="blocks each side must mine alone")
    ap.add_argument("--threads-a", type=int, default=None,
                    help="CPU threads of the first miner, on node1 (default 2; 4 with --long-partition)")
    ap.add_argument("--threads-b", type=int, default=None,
                    help="CPU threads of the isolated side's miner (default 4)")
    ap.add_argument("--threads-after", type=int, default=4, help="CPU threads of the miner after the heal")
    ap.add_argument("--kills", type=int, default=3, help="hard kills of node2")
    ap.add_argument("--kill-gap", type=int, default=1, help="blocks mined while node2 is down")
    ap.add_argument("--startup-kill-delays", type=float, nargs="*", default=[0.0, 0.2, 0.5, 1.0, 2.0],
                    help="seconds between `docker start` and `docker kill` in the start-up kills")
    ap.add_argument("--after-loss-blocks", type=int, default=3)
    ap.add_argument("--partition-timeout", type=float, default=3600)
    ap.add_argument("--heal-timeout", type=float, default=900)
    ap.add_argument("--keep", action="store_true", help="leave the containers for inspection")
    soak = ap.add_argument_group(
        "timed soak (--soak)",
        "--soak runs --soak-nodes nodes (default 6) and a miner on each of --soak-miner-nodes for "
        "--soak-hours. It starts with a long partition of --soak-island, cut while difficulty is low and "
        "healed only once the island's tip is more than --min-difficulty-ratio times as difficult as the "
        "heavier chain's first block after the fork (rule A's 1/16 condition; --light-blocks blocks at "
        "least) and the other side has more work. Then every --check-interval seconds it checks that all "
        "nodes agree on the tip, the supply invariant holds on each, nobody is banned and no ERROR or panic "
        "was logged, records memory and disk of every container (timeseries.jsonl), and runs one chaos "
        "event: SIGKILL or docker stop of a random node, a partition of 1 to 3 random nodes for 2 to 5 "
        "minutes, or a miner restart; once, at half time, node2's container is replaced on its volume "
        "(binary restart). Default prefix qbq-soak.")
    soak.add_argument("--soak", action="store_true", help="run the timed soak with chaos")
    soak.add_argument("--soak-hours", type=float, default=4.0)
    soak.add_argument("--soak-nodes", type=int, default=6)
    soak.add_argument("--soak-miner-nodes", type=int, nargs="+", default=[1, 3, 5])
    soak.add_argument("--soak-island", type=int, nargs="+", default=[5, 6])
    soak.add_argument("--check-interval", type=float, default=600)
    soak.add_argument("--agree-timeout", type=float, default=180,
                      help="soak: seconds all nodes have to show one tip at a check")
    soak.add_argument("--chaos-seed", type=int, default=20261205)
    soak.add_argument("--node-cpus", type=float, default=0.75)
    soak.add_argument("--node-memory", default="1g")
    soak.add_argument("--miner-threads", type=int, default=1)
    soak.add_argument("--long-partition-minutes", type=float, default=20,
                      help="soak: the long partition lasts at least this long")
    soak.add_argument("--restart-image", default=None,
                      help="soak: tag given to the image for the binary restart (default <image>-restart)")
    a = ap.parse_args()
    if a.soak and a.name_prefix == DEFAULT_PREFIX:
        a.name_prefix = "qbq-soak"
    if a.soak and a.restart_image is None:
        a.restart_image = a.image + "-restart"
    set_names(a.name_prefix)
    if a.threads_a is None:
        a.threads_a = 4 if a.long_partition else 2
    if a.threads_b is None:
        a.threads_b = 4
    if a.blocks is None:
        a.blocks = 12 if a.long_partition else 20
    if a.ahead_timeout is None:
        a.ahead_timeout = 180.0 * a.ahead_blocks + 3600
    if a.work is None:
        a.work = REPO / ".local" / "devnet" / (
            "docker-net-soak" if a.soak else "docker-net-long" if a.long_partition else "docker-net")
    a.work = a.work.resolve()
    a.work.mkdir(parents=True, exist_ok=True)

    t = Test(a)
    t.note("image " + a.image + ": " + docker(
        "image", "inspect", "-f",
        '{{.Id}}, source revision {{index .Config.Labels "org.opencontainers.image.revision"}}',
        a.image).stdout.strip())
    try:
        if a.soak:
            t.soak()
        elif a.long_partition:
            t.long_partition()
        else:
            t.main()
    except Exception as e:  # noqa: BLE001
        t.check("run completed without an exception", False, repr(e))
    finally:
        try:
            t.soak_save_logs() if a.soak else t.save_logs()
        finally:
            if not a.keep:
                t.soak_cleanup() if a.soak else t.cleanup()

    failed = [r for r in t.results if not r[1]]
    print(f"\n{len(t.results) - len(failed)} passed, {len(failed)} failed "
          f"in {time.time() - t.t_start:.0f} s")
    (a.work / "result.json").write_text(json.dumps({
        "image": a.image,
        "image_id": docker("image", "inspect", "-f", "{{.Id}}", a.image).stdout.strip(),
        "scenario": "soak" if a.soak else "long-partition" if a.long_partition else "normal",
        "arguments": {k: (str(v) if isinstance(v, Path) else v) for k, v in vars(a).items()},
        "checks": [{"check": n, "pass": ok, "detail": d} for n, ok, d in t.results],
        "facts": t.facts,
    }, indent=2), encoding="utf-8")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
