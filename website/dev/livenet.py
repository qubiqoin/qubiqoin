"""A small development network of REAL binaries for testing the sites against a real DNA (node).

    python website/dev/livenet.py run [--fresh]      start two devnet nodes and keep them running (foreground)
    python website/dev/livenet.py ctl miner-start ADDRESS [THREADS]
    python website/dev/livenet.py ctl miner-stop
    python website/dev/livenet.py ctl node-stop N    stop node N cleanly (the "node is down" test)
    python website/dev/livenet.py ctl node-start N
    python website/dev/livenet.py ctl status
    python website/dev/livenet.py ctl stop           stop everything cleanly and end `run`

Loopback only, development network only, no seeds. Ports 42700 to 42719 and nothing else:

    node0  archive   P2P 127.0.0.1:42700   API 127.0.0.1:42701     (what the explorer is pointed at)
                     with --geo-db: a test table that counts loopback addresses as one country, so that the
                     DNA Map's country view is exercised by a real node (it is a test table, not geography)
    node1  full      P2P 127.0.0.1:42710   API 127.0.0.1:42711     (shows "archive index not available")
                     with --public-api, the mode of the public explorer's node

Binaries: .local/wt-target/release (never target/release), or the directory in QBQ_LIVE_BIN.
Data:     .local/devnet/website/ (ignored by git), or the directory in QBQ_LIVE_WORK.

Every process is started with --stdin-control and is stopped by the documented line `stop`
on its standard input, which is why one manager process has to own them: `run` holds the
pipes, `ctl` leaves a command file for it and waits for the answer. Python standard library only.
"""
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time
import urllib.request

REPO = pathlib.Path(__file__).resolve().parents[2]
BIN = pathlib.Path(os.environ.get("QBQ_LIVE_BIN") or REPO / ".local" / "wt-target" / "release")
WORK = pathlib.Path(os.environ.get("QBQ_LIVE_WORK") or REPO / ".local" / "devnet" / "website")
CTL = WORK / "ctl"
EXE = ".exe" if os.name == "nt" else ""
GEO = WORK / "geo-test.csv"
GEO_COUNTRY = "DE"
GEO_ATTRIBUTION = "Test table of a development network: every loopback address is counted as DE"
NODES = {0: {"p2p": 42700, "api": 42701, "mode": "archive", "peers": [], "extra": ["--geo-db", str(GEO), "--geo-attribution", GEO_ATTRIBUTION]},
         1: {"p2p": 42710, "api": 42711, "mode": "full", "peers": [0], "extra": ["--public-api"]}}
# Web origins of the local preview (serve.py on these ports), for the node's --api-origin.
SITE_PORTS = {"com": 42706, "org": 42707}


def api(i):
    return f"http://127.0.0.1:{NODES[i]['api']}"


def get(url, timeout=4.0):
    try:
        with urllib.request.urlopen(url, timeout=timeout) as r:
            return json.loads(r.read().decode("utf-8"))
    except Exception:
        return None


class Proc:
    def __init__(self, name, args):
        self.name = name
        self.log = open(WORK / f"{name}.log", "ab")
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=self.log, stderr=subprocess.STDOUT,
                                  creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

    def alive(self):
        return self.p.poll() is None

    def stop(self, timeout=40.0):
        """The documented way: the line `stop`. Returns the exit status, or None if it had to be killed."""
        if self.alive():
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
                return None
        self.log.close()
        return self.p.returncode


class Manager:
    def __init__(self):
        self.nodes, self.miner, self.exits = {}, None, {}

    def start_node(self, i):
        if i in self.nodes and self.nodes[i].alive():
            return {"ok": True, "note": "already running"}
        n = NODES[i]
        data = WORK / f"node{i}"
        data.mkdir(parents=True, exist_ok=True)
        args = [str(BIN / ("qubiqoind" + EXE)), "--network", "devnet", "--data-dir", str(data),
                "--listen", f"127.0.0.1:{n['p2p']}", "--rpc", f"127.0.0.1:{n['api']}", "--mode", n["mode"],
                "--no-seeds", "--allow-private-peers", "--stdin-control"]
        for port in SITE_PORTS.values():
            args += ["--api-origin", f"http://127.0.0.1:{port}"]
        for j in n["peers"]:
            args += ["--peer", f"127.0.0.1:{NODES[j]['p2p']}"]
        if "--geo-db" in n["extra"] and not GEO.is_file():
            GEO.write_text(f"# {GEO_ATTRIBUTION}\n127.0.0.0,127.255.255.255,{GEO_COUNTRY}\n::1,::1,{GEO_COUNTRY}\n", encoding="utf-8")
        args += n["extra"]
        self.nodes[i] = Proc(f"node{i}", args)
        end = time.time() + 40
        while time.time() < end:
            if get(api(i) + "/v1/info") is not None:
                return {"ok": True, "pid": self.nodes[i].p.pid}
            if not self.nodes[i].alive():
                break
            time.sleep(0.3)
        return {"ok": False, "error": f"node{i} did not answer on its API"}

    def stop_node(self, i):
        if i not in self.nodes:
            return {"ok": False, "error": "not started"}
        code = self.nodes.pop(i).stop()
        self.exits[f"node{i}@{time.strftime('%H:%M:%S')}"] = code
        return {"ok": code == 0, "exit": code}

    def start_miner(self, address, threads):
        if self.miner and self.miner.alive():
            return {"ok": True, "note": "already running"}
        args = [str(BIN / ("qubiqoin-miner" + EXE)), "--node", api(0), "--address", address, "--backend", "cpu",
                "--threads", str(threads), "--json", "--stdin-control"]
        self.miner = Proc("miner", args)
        return {"ok": True, "pid": self.miner.p.pid}

    def stop_miner(self):
        if not self.miner:
            return {"ok": True, "note": "not running"}
        code, self.miner = self.miner.stop(), None
        self.exits[f"miner@{time.strftime('%H:%M:%S')}"] = code
        return {"ok": code == 0, "exit": code}

    def status(self):
        out = {"nodes": {}, "miner": bool(self.miner and self.miner.alive()), "exits": self.exits}
        for i in NODES:
            info = get(api(i) + "/v1/info") if i in self.nodes and self.nodes[i].alive() else None
            out["nodes"][str(i)] = {"running": i in self.nodes and self.nodes[i].alive(),
                                    "height": info.get("height") if info else None, "peers": info.get("peers") if info else None,
                                    "api": api(i), "mode": NODES[i]["mode"]}
        return out

    def handle(self, words):
        cmd = words[0] if words else ""
        if cmd == "miner-start":
            return self.start_miner(words[1], int(words[2]) if len(words) > 2 else 3)
        if cmd == "miner-stop":
            return self.stop_miner()
        if cmd == "node-stop":
            return self.stop_node(int(words[1]))
        if cmd == "node-start":
            return self.start_node(int(words[1]))
        if cmd == "status":
            return self.status()
        return {"ok": False, "error": "unknown command"}

    def shutdown(self):
        self.stop_miner()
        for i in sorted(self.nodes, reverse=True):
            self.stop_node(i)
        return self.exits


def run(fresh):
    if fresh and WORK.exists():
        for child in WORK.iterdir():
            if child.is_dir():
                shutil.rmtree(child, ignore_errors=True)
            else:
                child.unlink(missing_ok=True)
    CTL.mkdir(parents=True, exist_ok=True)
    for f in CTL.glob("*"):
        f.unlink(missing_ok=True)
    m = Manager()
    try:
        for i in NODES:
            print(f"node{i}:", m.start_node(i), flush=True)
        (WORK / "manager.pid").write_text(str(os.getpid()))
        print("running. `python website/dev/livenet.py ctl stop` ends it.", flush=True)
        while True:
            for f in sorted(CTL.glob("*.cmd")):
                words = f.read_text(encoding="utf-8").split()
                f.unlink(missing_ok=True)
                if words and words[0] == "stop":
                    exits = m.shutdown()
                    f.with_suffix(".done").write_text(json.dumps({"ok": all(v == 0 for v in exits.values()), "exits": exits}))
                    print("stopped:", exits, flush=True)
                    return 0
                try:
                    result = m.handle(words)
                except Exception as e:      # a bad command must not take the network down
                    result = {"ok": False, "error": repr(e)}
                f.with_suffix(".done").write_text(json.dumps(result))
                print(" ".join(words), "->", result, flush=True)
            time.sleep(0.25)
    finally:
        m.shutdown()
        (WORK / "manager.pid").unlink(missing_ok=True)


def ctl(words, timeout=90):
    if not (WORK / "manager.pid").is_file():
        raise SystemExit("livenet: no manager is running. Start one with: python website/dev/livenet.py run")
    name = f"{time.time_ns()}"
    tmp = CTL / (name + ".tmp")
    tmp.write_text(" ".join(words), encoding="utf-8")
    tmp.rename(CTL / (name + ".cmd"))
    done = CTL / (name + ".done")
    end = time.time() + timeout
    while time.time() < end:
        if done.is_file():
            time.sleep(0.05)
            text = done.read_text()
            done.unlink(missing_ok=True)
            print(text)
            return 0 if json.loads(text).get("ok", True) else 1
        time.sleep(0.2)
    raise SystemExit("livenet: the manager did not answer")


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "run":
        sys.exit(run("--fresh" in sys.argv[2:]))
    if len(sys.argv) >= 3 and sys.argv[1] == "ctl":
        sys.exit(ctl(sys.argv[2:]))
    raise SystemExit(__doc__)
