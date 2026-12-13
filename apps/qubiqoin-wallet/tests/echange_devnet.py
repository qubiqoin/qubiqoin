"""Run Echange against two temporary QBQ devnet wallets and Bitcoin regtest.

Set QBQ_REGTEST_BIN to the directory of bitcoind and bitcoin-cli. As for
e2e_devnet.py, use QUBIQOIN_WALLET_TEST_BIN_DIR to select a build. The
optional --shots flag uses Microsoft Edge and Python websocket-client to
capture the running wallet at 1536 by 1080, in dark mode.
"""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "apps" / "qubiqoin-wallet" / "tests"))
from walletctl import Wallet, ApiError, NO_WINDOW, PASSWORD_A, PASSWORD_B, port_open
from e2e_devnet import confirm_backup, run_plan, wait_synced

BTC = Path(os.environ["QBQ_REGTEST_BIN"])
SUFFIX = ".exe" if os.name == "nt" else ""
API = 42747


@contextmanager
def regtest(home):
    args = ["-regtest", f"-datadir={home}", "-rpcport=18443"]

    def rpc(*call):
        cli = [str(BTC / ("bitcoin-cli" + SUFFIX)), *args, "-rpcwait", "-rpcwaittimeout=15", *call]
        r = subprocess.run(cli, capture_output=True, text=True, timeout=30, creationflags=NO_WINDOW)
        if r.returncode:
            raise RuntimeError(call[0] + " failed " + r.stderr[:150])
        return r.stdout.strip()

    daemon = subprocess.Popen(
        [str(BTC / ("bitcoind" + SUFFIX)), *args, "-listen=0", "-connect=0", "-dnsseed=0",
         "-txindex=1", "-fallbackfee=0.00002", "-printtoconsole=0"],
        creationflags=NO_WINDOW, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
    try:
        cookie = Path(home) / "regtest" / ".cookie"
        deadline = time.monotonic() + 30
        while not cookie.is_file():
            if daemon.poll() is not None or time.monotonic() > deadline:
                raise RuntimeError("Local regtest startup failed")
            time.sleep(0.1)
        assert json.loads(rpc("getblockchaininfo"))["chain"] == "regtest"
        rpc("createwallet", "qubiqoin")
        rpc("generatetoaddress", "101", rpc("getnewaddress"))
        os.environ["QBQ_BITCOIN_REGTEST_COOKIE"] = str(cookie)
        os.environ["QBQ_BITCOIN_WALLET"] = "qubiqoin"
        yield rpc
    finally:
        if daemon.poll() is None:
            try:
                rpc("stop")
                daemon.wait(timeout=20)
            finally:
                if daemon.poll() is None:
                    daemon.kill()
                    daemon.wait()


def shot(w, name):
    from browser import Browser
    b = Browser(port=42783, width=1536, height=1080)
    try:
        b.open(w.page_url)
        b.wait("!document.getElementById('app').hidden && document.getElementById('modal').hidden",
               timeout=45, what="opened test wallet")
        b.js("window.qbqSetTheme('dark')")
        b.click('.rail-btn[data-tab="bitcoin"]')
        b.click_text("Refresh balance")
        b.wait("document.querySelector('#view-bitcoin').innerText.includes('pending')",
               what="connected regtest balance")
        b.click(f'.rail-btn[data-tab="{name}"]')
        b.wait(f"document.querySelector('#view-{name}').offsetParent !== null",
               what="visible Echange page")
        if name == "echange":
            b.wait("document.querySelector('#view-echange .offer-line') && !document.querySelector('#view-echange').innerText.includes('Disconnected')",
                   what="funded offer")
        else:
            b.wait("document.querySelector('#view-swaps').innerText.includes('Selected')",
                   what="selected contract")
        b.settle(1.2)
        assert b.js("document.getElementById('modal').hidden && document.documentElement.dataset.theme === 'dark'")
        path = ROOT / "docs" / "images" / f"wallet-{name}.png"
        b.shot(str(path))
        print("[QBQ-ECHANGE-DESKTOP] Captured " + path.name, flush=True)
    finally:
        b.close()


def test_swap(w, rpc, shots):
    def op(name, **params):
        return w.call("/api/echange/" + name, params)

    def create(name, password):
        created = w.call("/api/wallets/create", dict(name=name, password=password))
        assert confirm_backup(w, created["tokens"])["ok"]
        return created["id"], op("keys")

    def switch(identity):
        assert w.call("/api/wallets/use", {"id": identity})["unlocked"]
        wait_synced(w)

    def qbq_tx(txid):
        with urllib.request.urlopen(f"http://127.0.0.1:{API}/v1/tx/{txid}", timeout=5) as response:
            return json.load(response)

    def refused(name, **params):
        try:
            op(name, **params)
        except ApiError:
            return
        raise AssertionError("Unexpectedly accepted " + name)

    w.wait("devnet", lambda s: s["chain"]["stage"] == "ready", 90)
    w.call("/api/dna/inbound", {"allow_inbound": False, "upnp": False})
    seller, a = create("Seller", PASSWORD_A)
    assert w.call("/api/bitcoin/status", {})["sats"] > 0
    w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
    w.wait("devnet coins", lambda s: s["wallet"]["balance"]["available"] > 100_000_000, 150)
    w.call("/api/mining/stop", {})
    buyer, b = create("Buyer", PASSWORD_B)
    switch(seller)
    print("Two QBQ wallets and a local Bitcoin regtest wallet ready", flush=True)

    terms = dict(qbq_qubits=100_000_000, btc_sats=100_000, listed_at=int(time.time()) + 65,
                 hashlock=a["hashlock"], seller_qbq=a["qbq"], seller_btc=a["btc"],
                 buyer_qbq=b["qbq"], buyer_btc=b["btc"])
    preview = op("preview", terms=terms)
    assert preview["qbq_address"].startswith("dqbq1") and preview["btc_address"].startswith("bcrt1")
    refused("fund", terms=terms, seller=True, backed_up=False)
    plan = op("fund", terms=terms, seller=True, backed_up=True)
    assert plan["detail"]["address"] == preview["qbq_address"]
    outcome, _, _ = run_plan(w, plan, acknowledged=True)
    assert outcome["result"] == "sent", outcome.get("message")
    txid = outcome["txid"]
    w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
    deadline = time.monotonic() + 120
    while qbq_tx(txid)["confirmations"] < 6:
        if time.monotonic() > deadline:
            raise TimeoutError("Six QBQ confirmations")
        time.sleep(0.3)
    w.call("/api/mining/stop", {})
    index = next(o["index"] for o in qbq_tx(txid)["outputs"] if o["address"] == preview["qbq_address"])
    switch(buyer)
    op("import", terms=terms, seller=False)
    wait_synced(w)
    print("Signed, broadcast and confirmed QBQ deposit", flush=True)

    btc = op("bitcoin", terms=terms, seller=False, backed_up=True, qbq_point=f"{txid}:{index}")
    assert btc["address"] == preview["btc_address"] and btc["sats"] == terms["btc_sats"]
    signed = json.loads(rpc("walletprocesspsbt", btc["psbt"]))
    assert signed["complete"]
    raw = json.loads(rpc("finalizepsbt", signed["psbt"]))["hex"]
    btxid = rpc("sendrawtransaction", raw)
    rpc("generatetoaddress", "6", rpc("getnewaddress"))
    outputs = json.loads(rpc("getrawtransaction", btxid, "1"))["vout"]
    vout = next(o["n"] for o in outputs if o["scriptPubKey"].get("address") == preview["btc_address"])
    ticket = dict(terms=terms, deposits=dict(qbq_txid=txid, qbq_index=index, btc_txid=btxid, btc_index=vout), side="sell")
    switch(seller)
    assert op("publish", ticket=ticket)["ok"]
    refused("publish", ticket=ticket)
    identifier = dict(id=terms["hashlock"])
    refused("take", **identifier)
    print("Both funding deposits verified, repeated listing refused", flush=True)
    while time.time() < terms["listed_at"] + 1:
        time.sleep(0.2)
    if shots:
        shot(w, "echange")
    assert op("take", **identifier)["selected"]
    if shots:
        shot(w, "swaps")
    result = op("claim-btc", **identifier, confirmed=True)
    spend = result["btc_spend"]
    rpc("generatetoaddress", "6", rpc("getnewaddress"))
    switch(buyer)
    refused("publish", ticket=ticket, recovery=True, btc_spend=btxid)
    assert op("publish", ticket=ticket, recovery=True, btc_spend=spend)["ok"]
    status = op("refresh", **identifier, btc_spend=spend)
    assert status["cancelled"] and status["btc_spend"] == spend
    assert status["progress"]["btc"] == "claimed"
    assert not status["progress"]["settled"] and not status["progress"]["can_claim_qbq"]
    refused("claim-qbq", **identifier)
    op("cancel", **identifier)
    assert w.call("/api/echange")["orders"][0]["cancelled"]
    switch(seller)
    refused("refund-qbq", **identifier)
    print("[QBQ-ECHANGE-DESKTOP] PASS · confirmed BTC claim, recovered ticket and refused early QBQ spends", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shots", action="store_true")
    args = parser.parse_args()
    if any(port_open(p) for p in [18443, API - 1, API] + ([42783] if args.shots else [])):
        raise SystemExit("Test ports 18443, 42746 and 42747 (42783 with --shots) must be free")
    with tempfile.TemporaryDirectory() as home, regtest(home) as rpc:
        w = Wallet(str(Path(home) / "qbq"), network="devnet", dna_api=API, dna_p2p=API-1)
        try:
            test_swap(w, rpc, args.shots)
        finally:
            w.quit()
