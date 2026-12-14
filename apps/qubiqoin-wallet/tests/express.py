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


def relay(port, stack, missing, pool=None):
    """The Light test can selectively lose an ancestor without disconnecting."""
    class Proxy(http.server.BaseHTTPRequestHandler):
        # Reuse the paired loopback connections during the 1,000-output
        # checks. A new socket per lookup can exhaust Windows test ports.
        protocol_version = "HTTP/1.1"

        def setup(self):
            super().setup()
            self.upstream = http.client.HTTPConnection("127.0.0.1", port, timeout=30)

        def finish(self):
            self.upstream.close()
            super().finish()

        def handle_one_request(self):
            self.raw_requestline = None
            try:
                super().handle_one_request()
            except ConnectionResetError:
                # Windows may reset an idle keep-alive connection instead
                # of returning EOF. Do not hide failures during forwarding.
                if self.raw_requestline is not None:
                    raise
                self.close_connection = True

        def log_message(self, *args):
            pass

        def forward(self):
            if pool is not None and self.command == "POST":
                # A simulated queue must never accept broadcasts. The real
                # end-to-end transfer below runs without a queue override.
                self.send_error(403)
                return
            if self.path in missing:
                self.send_error(404)
                return
            body = self.rfile.read(int(self.headers.get("content-length", "0")))
            self.upstream.request(self.command, self.path, body, {"Content-Type": "application/json"})
            response = self.upstream.getresponse()
            data = response.read()
            if pool is not None and self.path in ("/v1/fee", "/v1/mempool") and response.status == 200:
                # The Light fee tests vary only the two public queue
                # responses. Never patch the authenticated wallet API.
                report = pool(self.path, json.loads(data))
                if report is None:
                    self.send_error(502)
                    return
                data = json.dumps(report).encode()
            self.send_response(response.status)
            self.send_header("Content-Type", response.getheader("Content-Type", "application/json"))
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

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


def studio_wallet(root, stack, mode, port, missing, pool=None):
    """Copy the private fixture and open the funded Devnet test wallet."""
    source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e")) / "devnet"
    light_port = relay(port, stack, missing, pool) if mode == "light" else None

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
    return wallet, wid, state


def run(mode):
    with tempfile.TemporaryDirectory(prefix="qbq-express-") as root, sync_playwright() as pw, ExitStack() as stack:
        port = int(os.environ.get("QBQ_EXPRESS_PORT", 42898))
        missing = set()
        wallet, wid, state = studio_wallet(root, stack, mode, port, missing)
        print(mode, "starting balance", state["wallet"]["balance"], "coins", len(state["wallet"]["coins"]), flush=True)
        options = wallet.call("/api/send/options")
        minimum = options["min_relay"]
        # This private chain is idle. Neither the batch nor its follow-up
        # payment gains a block by paying above minimum. See fee_ui.py for
        # a congested node view and priority review without broadcasting.
        assert options["adaptive"] and options["rates"]["economy"] == minimum == 1
        assert options["rates"]["normal"] == minimum and options["rates"]["standard"] == 10
        assert options["rates"]["express"] is None
        # Spend both fixture coins. Only the pending change remains.
        recipients = [{"address": target(i), "amount": "0.004"} for i in range(1000)]
        for rows, rate in ((recipients + recipients[:1], minimum), (recipients[:2], 1001)):
            try:
                wallet.call("/api/send/split", {"wallet": wid, "recipients": rows, "fee_rate": rate, "express": len(rows) == 2})
                raise AssertionError("Invalid split accepted")
            except ApiError as e:
                if len(rows) > 1000:
                    assert "1,000" in str(e), e
                else:
                    assert "priority" in str(e).lower(), e

        browser = pw.chromium.launch()
        stack.callback(browser.close)
        page = browser.new_page(viewport={"width": 1320, "height": 900})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(wallet.page_url)
        page.locator('[data-tab="split"]').click()
        page.click("#splitPaste")
        page.fill("#splitBulk", "\n".join(r["address"] + ", " + r["amount"] for r in recipients))
        expect(page.locator("#splitOut")).to_contain_text("0.00000116 QBQ")
        expect(page.locator("#splitEconomy")).to_be_enabled()
        expect(page.locator("#splitEconomy")).to_have_attribute("aria-pressed", "true")
        with page.expect_response(lambda r: r.url.endswith("/api/send/split"), timeout=100000) as response:
            page.click("#splitReview")
        assert response.value.ok, response.value.text()[:300]
        expect(page.locator("#signBtn")).to_be_disabled(timeout=20000)
        expect(page.locator("#modal")).not_to_contain_text("Q-Express")
        expect(page.locator("#modal")).to_contain_text(target(0))
        page.locator("#modal").get_by_role("button", name="Next", exact=True).first.click()
        expect(page.locator("#modal")).to_contain_text(target(25))
        plan = wallet.state()["plan"]
        assert len(plan["detail"]["split"]) == 1000 and len(plan["outputs"]) == 1001 and plan["inputs"] == 2
        assert time.time() < plan["review_expires"] <= time.time() + 1200
        assert not plan["express"] and plan["fee_rate"] == minimum
        assert plan["fee"] == (plan["size"] * minimum + 999) // 1000 == 116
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
        expect(page.locator("#feeOut")).to_contain_text("0.00000038 QBQ")
        expect(page.locator("#feeEconomy")).to_have_attribute("aria-pressed", "true")
        page.click("#feeStandard")
        expect(page.locator("#feeOut")).to_contain_text("0.00000373 QBQ")
        page.click("#reviewBtn")
        expect(page.locator("#signBtn")).to_be_visible()
        child = wallet.state()["plan"]
        assert child["inputs"] == 1 and child["input_list"][0]["outpoint"] == change["outpoint"]
        assert not child["express"] and child["fee_rate"] == 10
        assert child["fee"] == (child["size"] * 10 + 999) // 1000 == 373
        print(mode, "signing second payment using only the unconfirmed change", flush=True)
        child_id = sign(wallet, child)
        state = wallet.state()
        assert state["wallet"]["balance"]["eligible_change"] == child["change"]
        assert any(c["depth"] == 2 and c["spendable"] and c["outpoint"].startswith(child_id) for c in state["wallet"]["coins"])
        assert not errors, errors
        print(mode, "second payment accepted without mining", flush=True)
        if mode == "light":
            third = wallet.call("/api/send/plan", {"recipient": target(1002), "amount": "0.01",
                                "fee_rate": minimum, "express": False})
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
