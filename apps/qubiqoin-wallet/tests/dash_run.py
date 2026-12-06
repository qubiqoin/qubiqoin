"""Release 1.0.2: the dashboard, the live DNA Map and the GPU telemetry, seen running.

Two runs, each in temporary data directories that are removed at the end:

  devnet   the release wallet with its own DNA, a second Devnet node peered with it, and the
           real miner on the CPU (2 threads), for MINUTES minutes (default 8). The dashboard is
           open the whole time and fills with what the miner and the DNA report; a payment to
           the wallet's own address is made now and then once coins are spendable, so the
           mempool has real transactions. Screenshots: the dashboard (light, dark, kiosk) at
           1920x1080, the overview with its map column at 1280 and 1600 px, Mining, DNA.
  mainnet  the release wallet on mainnet with its own DNA on ports 427xx (no miner, nothing
           listening for others, update checks off), only for the map: the real countries the
           DNA observes and the lines to the country of its peer. A throwaway wallet with no
           coins is created so that the overview opens; its files are deleted at the end.

The binaries are copied from target/release into a temporary folder first (with the country
table of .local/geo, as a release package lays it out), so a running build is not locked.
No mainnet port of this computer's own node (40333, 40334) is used, and no GPU miner is
started: the cards are only read, through NVML.

    python apps/qubiqoin-wallet/tests/dash_run.py [devnet] [mainnet]
"""

import json
import os
import shutil
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(ROOT, ".local", "ui-1.0.2")
TMP = tempfile.mkdtemp(prefix="qbq-102-")
BIN = os.path.join(TMP, "bin")
os.makedirs(os.path.join(BIN, "geo"))
for name in ("qubiqoin-wallet", "qubiqoind", "qubiqoin-miner"):
    shutil.copy2(os.path.join(ROOT, "target", "release", name + ".exe"), BIN)
GEO = os.path.join(ROOT, ".local", "geo", "dbip-country-lite.csv")
if os.path.exists(GEO):
    shutil.copy2(GEO, os.path.join(BIN, "geo", "dbip-country-lite.csv"))
os.environ["QUBIQOIN_WALLET_TEST_BIN_DIR"] = BIN
os.environ.setdefault("QUBIQOIN_WALLET_TEST_PORT_BASE", "42744")

sys.path.insert(0, HERE)
from browser import Browser  # noqa: E402
from walletctl import API_A, API_B, API_M, P2P_A, P2P_B, P2P_M, PASSWORD_A, Node, Wallet, log  # noqa: E402

MINUTES = float(os.environ.get("MINUTES", "8"))
report = {"started": time.strftime("%Y-%m-%d %H:%M:%S"), "screenshots": [], "samples": [], "problems": []}


def settings(data, network, extra):
    d = os.path.join(data, network)
    os.makedirs(d, exist_ok=True)
    s = {"version": 2, "first_run_done": True, "auto_update": False, "update_check_minutes": 0, "auto_lock_minutes": 60}
    s.update(extra)
    with open(os.path.join(d, "settings.json"), "w", encoding="utf-8") as f:
        json.dump(s, f)


def shot(b, name, what):
    path = os.path.join(OUT, name + ".png")
    size = b.shot(path)
    report["screenshots"].append({"file": os.path.relpath(path, ROOT).replace(os.sep, "/"), "what": what, "bytes": size})
    log(f"  {name}.png  {size // 1024} kB  {what}")


def problems(b, where):
    if b.problems:
        report["problems"].extend(f"{where}: {p}" for p in b.problems)
        b.problems.clear()


def confirm_backup(w, tokens):
    quiz = w.call("/api/wallets/backup-quiz", {})
    return w.call("/api/wallets/confirm-backup", {"answers": [{"position": p, "token": tokens[p - 1]} for p in quiz["positions"]]})


def theme(b, which):
    b.js(f"(() => {{ if (document.documentElement.getAttribute('data-theme') !== {json.dumps(which)}) window.qbqToggleTheme(); }})()")
    b.settle(1.2)


def tab(b, name, settle=1.5):
    b.click(f'.rail-btn[data-tab="{name}"]')
    b.settle(settle)


def dash_open(b):
    if b.js("document.getElementById('dash') && !document.getElementById('dash').hidden"):
        return
    b.click("#dashBtn")
    b.wait("!!document.getElementById('dash') && !document.getElementById('dash').hidden", 10, "the dashboard")
    b.settle(1.5)


def dash_text(b):
    return json.loads(b.js("""JSON.stringify(Object.fromEntries(['rate','net','share','height','peers','pool'].map(k => [k,
      (document.getElementById('dkv-' + k) || {}).textContent || ''])))"""))


def task_ms_per_s(b, seconds):
    """Main-thread time of the page while the dashboard is open, from DevTools metrics."""
    b.cmd("Performance.enable")
    m0 = {x["name"]: x["value"] for x in b.cmd("Performance.getMetrics")["metrics"]}
    time.sleep(seconds)
    m1 = {x["name"]: x["value"] for x in b.cmd("Performance.getMetrics")["metrics"]}
    return round((m1["TaskDuration"] - m0["TaskDuration"]) * 1000 / seconds, 2), round((m1["ScriptDuration"] - m0["ScriptDuration"]) * 1000 / seconds, 2)


def devnet():
    data, node_dir = os.path.join(TMP, "devnet-wallet"), os.path.join(TMP, "devnet-node2")
    settings(data, "devnet", {"allow_inbound": True, "manual_peers": [f"127.0.0.1:{P2P_B}"]})
    node2 = Node(node_dir, api=API_B, p2p=P2P_B, peers=[f"127.0.0.1:{P2P_A}"])
    w = Wallet(data, dna_api=API_A, dna_p2p=P2P_A)
    b = None
    try:
        w.wait("the DNA to be ready", lambda s: s["chain"]["stage"] == "ready", 120)
        created = w.call("/api/wallets/create", {"name": "Rig wallet", "password": PASSWORD_A})
        confirm_backup(w, created["tokens"])
        del created
        w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        b = Browser(port=42797, width=1920, height=1080)
        b.open(w.page_url)
        b.wait("!document.getElementById('app').hidden", 60, "the wallet")
        b.settle(1.0)
        dash_open(b)
        start, last_tx, txs = time.time(), 0.0, 0
        while time.time() - start < MINUTES * 60:
            s = w.state()
            m, ch = s["miner"], s["chain"]
            sample = {"t": round(time.time() - start), "phase": m["phase"], "hashrate_hs": m["hashrate_hs"], "height": ch["height"],
                      "accepted_shares": m["accepted_shares"], "blocks": m["blocks"], "gpus": len(m["gpus"]),
                      "spendable": s["wallet"]["mining"]["spendable"] if s["wallet"] else None, "page": dash_text(b)}
            report["samples"].append(sample)
            log(f"  t={sample['t']:>4}s height {ch['height']} hashrate {m['hashrate_hs']} shares {m['accepted_shares']} page {sample['page']}")
            # A payment to itself now and then, once coins can be spent: real mempool entries.
            if s["wallet"] and s["wallet"]["balance"]["available"] > 2 * 10**8 and time.time() - last_tx > 75 and not s["signing"]["active"]:
                last_tx = time.time()
                try:
                    rate = w.call("/api/send/options")["rates"]["normal"]
                    plan = w.call("/api/send/plan", {"recipient": s["wallet"]["receive"]["current"], "amount": "0.5", "fee_rate": rate})
                    w.call("/api/send/execute", {"id": plan["id"], "acknowledged": True})
                    txs += 1
                except Exception as e:  # noqa: BLE001
                    report["problems"].append(f"payment {txs + 1}: {e}")
            time.sleep(20)
        report["devnet_payments"] = txs
        ms, script = task_ms_per_s(b, 30)
        report["dashboard_main_thread_ms_per_s"] = {"task": ms, "script": script, "window_s": 30, "size": "1920x1080", "theme": "light"}
        log(f"  the open dashboard used {ms} ms of main-thread time per second ({script} ms script)")
        theme(b, "light")
        shot(b, "dashboard-light-1920x1080", "Dashboard, light, after the live Devnet run")
        theme(b, "dark")
        shot(b, "dashboard-dark-1920x1080", "Dashboard, dark")
        b.click("#dkKiosk")
        b.settle(5.0)
        shot(b, "dashboard-kiosk-1920x1080", "Dashboard, kiosk look (controls hidden after a few quiet seconds)")
        b.click("#dkKiosk")
        b.js("document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))")
        b.settle(0.6)
        report["esc_closes_the_dashboard"] = bool(b.js("document.getElementById('dash').hidden"))
        theme(b, "light")
        for width, height in ((1280, 860), (1600, 900)):
            b.size(width, height)
            tab(b, "overview", 3.0)
            shot(b, f"overview-devnet-{width}-light", f"Overview with the live DNA Map column, {width} px, Devnet (no countries on a private network)")
        tab(b, "mining", 4.0)
        b.js("document.getElementById('gpuCard').scrollIntoView({block: 'center'})")
        b.settle(1.0)
        shot(b, "mining-gpu-telemetry-1600-light", "Mining: the graphics card read through NVML (the RTX 4090 mines mainnet for another program)")
        b.js("document.getElementById('page').scrollTop = 0")
        theme(b, "dark")
        b.settle(1.0)
        shot(b, "mining-1600-dark", "Mining, dark")
        theme(b, "light")
        problems(b, "devnet")
        report["devnet_last_state"] = {k: w.state()["miner"][k] for k in ("phase", "hashrate_hs", "accepted_shares", "blocks", "uptime_secs", "gpus")}
    finally:
        if b:
            b.close()
        try:
            w.call("/api/mining/stop", {})
        except Exception:  # noqa: BLE001
            pass
        log("devnet wallet ended with status", w.quit())
        log("second node ended with status", node2.stop())


def mainnet():
    data = os.path.join(TMP, "mainnet-wallet")
    settings(data, "mainnet", {"allow_inbound": False})
    w = Wallet(data, network="mainnet", dna_api=API_M, dna_p2p=P2P_M)
    b = None
    try:
        w.wait("the mainnet DNA to catch up", lambda s: s["chain"]["stage"] == "ready", 1200, every=3)
        created = w.call("/api/wallets/create", {"name": "Map check (empty, deleted after)", "password": PASSWORD_A})
        confirm_backup(w, created["tokens"])
        del created
        deadline = time.time() + 600
        nm = None
        while time.time() < deadline:
            d = w.call("/api/dashboard")
            nm = d.get("netmap") or {}
            if len(nm.get("countries") or []) >= 3 and nm.get("peer_countries"):
                break
            time.sleep(15)
        report["mainnet_map"] = {"nodes_total": nm.get("nodes_total"), "countries": nm.get("countries"), "peer_countries": nm.get("peer_countries"), "peers_reported": nm.get("peers_reported")}
        log("  mainnet map:", json.dumps(report["mainnet_map"]))
        b = Browser(port=42797, width=1600, height=900)
        b.open(w.page_url)
        b.wait("!document.getElementById('app').hidden", 60, "the wallet")
        for width, height in ((1280, 860), (1600, 900)):
            b.size(width, height)
            tab(b, "overview", 8.0)
            shot(b, f"overview-mainnet-{width}-light", f"Overview with the live DNA Map column, {width} px, mainnet: real countries and the line to the peer")
        theme(b, "dark")
        tab(b, "overview", 4.0)
        shot(b, "overview-mainnet-1600-dark", "Overview with the map column, 1600 px, dark")
        theme(b, "light")
        tab(b, "dna", 8.0)
        b.js("document.getElementById('dnaMap').scrollIntoView({block: 'center'})")
        b.settle(1.5)
        shot(b, "dna-map-mainnet-1600-light", "DNA tab: the map in the same visual language")
        b.size(1920, 1080)
        dash_open(b)
        b.settle(8.0)
        shot(b, "dashboard-mainnet-1920x1080-light", "Dashboard on mainnet (no miner): the network, the blocks, the map")
        ms, script = task_ms_per_s(b, 60)
        report["mainnet_dashboard_main_thread_ms_per_s"] = {"task": ms, "script": script, "window_s": 60, "size": "1920x1080"}
        log(f"  the open dashboard on mainnet used {ms} ms of main-thread time per second ({script} ms script)")
        theme(b, "dark")
        shot(b, "dashboard-mainnet-1920x1080-dark", "Dashboard on mainnet, dark")
        theme(b, "light")
        problems(b, "mainnet")
    finally:
        if b:
            b.close()
        log("mainnet wallet ended with status", w.quit())


def main():
    which = [a for a in sys.argv[1:] if not a.startswith("--")] or ["devnet", "mainnet"]
    os.makedirs(OUT, exist_ok=True)
    try:
        for name in which:
            log(name)
            {"devnet": devnet, "mainnet": mainnet}[name]()
    finally:
        report["ended"] = time.strftime("%Y-%m-%d %H:%M:%S")
        old = {}
        path = os.path.join(OUT, "run.json")
        if os.path.exists(path):
            with open(path, "r", encoding="utf-8") as f:
                old = json.load(f)
        old.update({k: v for k, v in report.items() if k != "screenshots"})
        old["screenshots"] = [x for x in old.get("screenshots", []) if x["file"] not in {y["file"] for y in report["screenshots"]}] + report["screenshots"]
        with open(path, "w", encoding="utf-8") as f:
            json.dump(old, f, indent=1)
        shutil.rmtree(TMP, ignore_errors=True)
        log("problems reported by the page:" if report["problems"] else "the page reported no console error, exception or policy violation")
        for p in report["problems"]:
            log("  " + p)


if __name__ == "__main__":
    main()
