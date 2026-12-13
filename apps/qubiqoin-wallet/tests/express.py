"""Private Devnet. Prove one change output can fund consecutive sends.

Use disposable copies of the Studio fixture only. The deterministic bulk
destinations have no usable private keys and must never be used off Devnet.
"""
from contextlib import ExitStack
import hashlib
import http.client
import http.server
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import threading
import time

from playwright.sync_api import expect, sync_playwright
from walletctl import ApiError, Wallet, WORK, PASSWORD_B

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools" / "refimpl"))
from qbqref.address import encode_address


def target(i):
    return encode_address("dqbq", hashlib.sha256(f"test-devnet-{i}".encode()).digest())


def relay(port, stack, missing):
    """The Light test can selectively lose an ancestor without disconnecting."""
    class Proxy(http.server.BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def forward(self):
            if self.path in missing:
                self.send_error(404)
                return
            upstream = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
            try:
                body = self.rfile.read(int(self.headers.get("content-length", "0")))
                upstream.request(self.command, self.path, body, {"Content-Type": "application/json"})
                response = upstream.getresponse()
                data = response.read()
                self.send_response(response.status)
                self.send_header("Content-Type", response.getheader("Content-Type", "application/json"))
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            finally:
                upstream.close()

        do_GET = do_POST = forward

    proxy = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Proxy)
    stack.callback(proxy.server_close)
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    stack.callback(proxy.shutdown)
    return proxy.server_address[1]


def sign(wallet, plan):
    wallet.call("/api/send/execute", {"id": plan["id"], "acknowledged": True})
    state, _ = wallet.wait("signing", lambda s: s["signing"]["outcome"], 480, every=0.2)
    outcome = state["signing"]["outcome"]
    assert outcome["result"] == "sent", outcome.get("message")
    return outcome["txid"]


def run(mode):
    with tempfile.TemporaryDirectory(prefix="qbq-express-") as root, sync_playwright() as pw, ExitStack() as stack:
        source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e")) / "devnet"
        port = int(os.environ.get("QBQ_EXPRESS_PORT", 42898))
        missing = set()
        light_port = relay(port, stack, missing) if mode == "light" else None

        def start(name, offset):
            data = Path(root) / name
            network = data / "devnet"
            shutil.copytree(source, network, ignore=shutil.ignore_patterns("dna") if offset else None)
            settings = network / "settings.json"
            config = json.loads(settings.read_text())
            config.update(auto_update=False, update_check_minutes=0, allow_inbound=False, upnp=False,
                          manual_peers=[], first_run_done=True, dna_mode=name,
                          mining={"resume": False, "was_running": False}, sounds=False,
                          light_nodes=[f"http://127.0.0.1:{light_port}"] if offset else [])
            settings.write_text(json.dumps(config))
            wallet = Wallet(str(data), network="devnet", dna_api=port + offset, dna_p2p=port + offset - 1)
            stack.callback(wallet.quit)
            state, _ = wallet.wait(name + " connects", lambda s: s["chain"]["stage"] == "ready", 90)
            assert state["app"]["devnet"] and state["chain"]["mode"] == name
            return wallet

        full = start("full", 0)
        wallet = full if mode == "full" else start("light", 2)
        wid = next(x["id"] for x in wallet.state()["wallets"] if x["name"] == "Second wallet")
        wallet.call("/api/unlock", {"id": wid, "password": PASSWORD_B})
        state, _ = wallet.wait("catch up", lambda s: s["chain"]["height"] == s["wallet"]["height"], 90)
        print(mode, "starting balance", state["wallet"]["balance"], "coins", len(state["wallet"]["coins"]), flush=True)
        rates = wallet.call("/api/send/options")["rates"]
        assert rates["express"] and 0 < rates["normal"] < rates["express"] <= 10000
        # Spend both fixture coins. Only the pending change remains.
        recipients = [{"address": target(i), "amount": "0.004"} for i in range(1000)]
        for rows, rate in ((recipients + recipients[:1], rates["normal"]), (recipients[:2], rates["express"] + 1)):
            try:
                wallet.call("/api/send/split", {"wallet": wid, "recipients": rows, "fee_rate": rate, "express": len(rows) == 2})
                raise AssertionError("Invalid split accepted")
            except ApiError as e:
                assert "1,000" in str(e) or "Q-Express" in str(e), e

        browser = pw.chromium.launch()
        stack.callback(browser.close)
        page = browser.new_page(viewport={"width": 1320, "height": 900})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(wallet.page_url)
        page.locator('[data-tab="split"]').click()
        page.click("#splitPaste")
        page.fill("#splitBulk", "\n".join(r["address"] + ", " + r["amount"] for r in recipients))
        page.click("#splitExpress")
        with page.expect_response(lambda r: r.url.endswith("/api/send/split"), timeout=100000) as response:
            page.click("#splitReview")
        assert response.value.ok, response.value.text()[:300]
        expect(page.locator("#signBtn")).to_be_disabled(timeout=20000)
        expect(page.locator("#modal")).to_contain_text("Q-Express")
        expect(page.locator("#modal")).to_contain_text(target(0))
        page.locator("#modal").get_by_role("button", name="Next", exact=True).first.click()
        expect(page.locator("#modal")).to_contain_text(target(25))
        plan = wallet.state()["plan"]
        assert len(plan["detail"]["split"]) == 1000 and len(plan["outputs"]) == 1001 and plan["inputs"] == 2
        assert time.time() < plan["review_expires"] <= time.time() + 1200
        assert plan["express"] and plan["fee_rate"] == rates["express"]
        assert plan["fee"] <= plan["fee_ceiling"] and plan["detail"]["amount"] == 400000000
        print(mode, "signing 1,000-output split", plan["size"], "bytes", flush=True)
        parent_id = sign(wallet, plan)
        state = wallet.state()
        b = state["wallet"]["balance"]
        print(mode, "parent accepted", b, flush=True)
        assert b["available"] == 0 and b["eligible_change"] == plan["change"] == b["spendable"]
        change = next(c for c in state["wallet"]["coins"] if not c["confirmed"] and c["spendable"] and c["outpoint"].startswith(parent_id))
        page.reload()
        page.locator('[data-tab="send"]').click()
        expect(page.locator("#sendAvail")).to_contain_text("pending change is available")
        page.fill("#sendTo", target(1001))
        page.fill("#sendAmt", "0.01")
        page.click("#feeExpress")
        expect(page.locator("#feeExpress")).to_have_attribute("aria-pressed", "true")
        page.click("#reviewBtn")
        expect(page.locator("#signBtn")).to_be_visible()
        child = wallet.state()["plan"]
        assert child["inputs"] == 1 and child["input_list"][0]["outpoint"] == change["outpoint"]
        assert child["express"] and child["fee_rate"] == rates["express"]
        print(mode, "signing second payment using only the unconfirmed change", flush=True)
        child_id = sign(wallet, child)
        state = wallet.state()
        assert state["wallet"]["balance"]["eligible_change"] == child["change"]
        assert any(c["depth"] == 2 and c["spendable"] and c["outpoint"].startswith(child_id) for c in state["wallet"]["coins"])
        assert not errors, errors
        print(mode, "second payment accepted without mining", flush=True)
        if mode == "light":
            third = wallet.call("/api/send/plan", {"recipient": target(1002), "amount": "0.01",
                                "fee_rate": rates["express"], "express": True})
            missing.add("/v1/tx/" + parent_id)
            wallet.wait("lost ancestor", lambda s: s["wallet"]["balance"]["spendable"] == 0, 30)
            wallet.call("/api/send/execute", {"id": third["id"], "acknowledged": True})
            failed, _ = wallet.wait("blocked signing", lambda s: s["signing"]["outcome"], 30)
            assert failed["signing"]["outcome"]["result"] == "failed"
            assert failed["wallet"]["balance"]["eligible_change"] == 0
            missing.clear()
            wallet.wait("restored ancestor", lambda s: s["wallet"]["balance"]["spendable"] == child["change"], 30)
            print(mode, "a missing ancestor blocked a reviewed payment until reverified", flush=True)


if __name__ == "__main__":
    for name in sys.argv[1:] or ["full", "light"]:
        assert name in ("full", "light")
        run(name)
