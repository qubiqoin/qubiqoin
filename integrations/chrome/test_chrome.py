"""Run against a fresh Chrome for Testing profile. No wallet or private data needed."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from zipfile import ZipFile

from playwright.sync_api import sync_playwright, expect

from build import build, OUT, ROOT

PUBLIC = "qbq1qe7wfuvw08c75nptre74uz8elasvkswut7hhfg4xa9lnwe0edlk8s2xrdwn"
API = "https://api.qubiqoin.com/v1/"


class PairTest(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/chrome":
            self.server.capture = (self.path, self.headers.get("Sec-Fetch-Site"), self.headers.get("Origin"),
                                   self.headers.get("Sec-Fetch-Mode"), self.headers.get("Sec-Fetch-Dest"))
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<title>Pairing fixture</title>")


def check_link(page, context):
    with ThreadingHTTPServer(("127.0.0.1", 0), PairTest) as local:
        thread = Thread(target=local.serve_forever, daemon=True)
        thread.start()
        page.locator('[data-tab="link"]').click()
        for invalid in ["QBQ-65536-" + "b" * 32, "QBQ-1023-" + "a" * 32,
                        "QBQ-12345-" + "b" * 32 + "/extra", "QBQ-54321-" + "E" * 32]:
            page.locator("#code").fill(invalid)
            page.locator("#linkForm button").click()
            expect(page.locator("#notice")).to_contain_text("new pairing code")
            expect(page.locator("#code")).to_have_value("")
        port = local.server_port
        secret = "c" * 32
        page.locator("#code").fill(f"QBQ-{port}-{secret}")
        with context.expect_page() as paired:
            page.locator("#linkForm button").click()
        child = paired.value
        child.wait_for_load_state()
        assert child.url == f"http://127.0.0.1:{port}/chrome#pair-{secret}"
        print("Loopback (path, Sec-Fetch-Site, Origin, Mode, Dest)", local.capture)
        child.close()
        assert secret not in json.dumps(page.evaluate("chrome.storage.local.get(null)"))
        local.shutdown()
        thread.join()
        assert local.capture == ("/chrome", "cross-site", None, "navigate", "document")


def check_desktop(page, ctx):
    sys.path.insert(0, str(ROOT / "apps/qubiqoin-wallet/tests"))
    from walletctl import Wallet, PASSWORD_A
    with TemporaryDirectory(prefix="qbq-pair-devnet-") as work:
        wallet = Wallet(work, dev=True, network="devnet", dna_p2p=42960, dna_api=42961)
        try:
            created = wallet.call("/api/wallets/create", {"name": "Extension test", "password": PASSWORD_A})
            quiz = wallet.call("/api/wallets/backup-quiz", {})
            answers = [{"position": p, "token": created["tokens"][p - 1]} for p in quiz["positions"]]
            assert wallet.call("/api/wallets/confirm-backup", {"answers": answers})["ok"]
            wallet.call("/api/dna/inbound", {"allow_inbound": False, "upnp": False})
            code = wallet.call("/api/chrome/issue", {})["code"]
            page.locator('[data-tab="link"]').click()
            page.locator("#code").fill(code)
            with ctx.expect_page() as paired:
                page.locator("#linkForm button").click()
            tab = paired.value
            tab.set_viewport_size({"width": 1400, "height": 940})
            tab.wait_for_load_state()
            expect(tab.locator("#app")).to_be_visible(timeout=12000)
            assert tab.url == wallet.origin + "/chrome"
            assert tab.evaluate("document.documentElement.classList.contains('companion')")
            expect(tab.locator('.rail-btn[data-tab="send"]')).to_be_hidden()
            expect(tab.locator('.rail-btn[data-tab="settings"]')).to_be_hidden()
            expect(tab.locator('.rail-btn[data-tab="echange"]')).to_be_visible()
            tab.locator('.rail-btn[data-tab="echange"]').click(timeout=6000)
            # The paired grant must also be denied privileged commands server-side.
            denied = tab.evaluate("""async () => {
              const response = await fetch('/api/chrome/issue', {
                method: 'POST', body: '{}', headers: {'content-type': 'application/json',
                  'x-qbq-token':sessionStorage.getItem('qbq-wallet-session')}});
              return response.status;
            }""")
            assert denied == 401, denied
            wallet.call("/api/lock", {})
            expect(tab.get_by_text("This read-only session has ended.", exact=False)).to_be_visible(timeout=10000)
            assert tab.evaluate("sessionStorage.getItem('qbq-wallet-session') === null")
            tab.close()
            print("Desktop pairing, read-only scope and lock revocation passed.")
        finally:
            wallet.quit()


def run(live, desktop):
    package = build()
    with TemporaryDirectory(prefix="qbq-chrome-") as work, sync_playwright() as pw:
        directory = Path(work) / "extension"
        with ZipFile(package) as bundle:
            assert bundle.testzip() is None
            bundle.extractall(directory)
        ctx = pw.chromium.launch_persistent_context(
            user_data_dir=str(Path(work) / "profile"), headless=True, channel="chromium",
            executable_path=pw.chromium.executable_path, viewport={"width": 396, "height": 590},
            device_scale_factor=2, args=[f"--disable-extensions-except={directory}", f"--load-extension={directory}"],
        )
        try:
            worker = ctx.service_workers[0] if ctx.service_workers else ctx.wait_for_event("serviceworker", timeout=12000)
            page = ctx.new_page()
            errors = []
            page.on("pageerror", lambda exc: errors.append(str(exc)))
            page.on("console", lambda msg: print(msg.text) if msg.type == "error" and "net::ERR_FAILED" not in msg.text else None)
            endpoint = worker.url.rsplit("/", 1)[0] + "/wallet.html"
            print("Testing", pw.chromium.executable_path)
            fixtures = {
                "info": {"chain_id": "qubiqoin-mainnet-1", "network": "mainnet", "height": 11213},
                "netmap": {"network": "mainnet", "nodes": [{}], "geography": "country",
                           "countries": [{"country": "GE", "nodes": 1, "lat": 42, "lon": 43}]},
                "name/alex": {"name": "alex", "state": "active", "target": PUBLIC},
                "address/" + PUBLIC: {"address": PUBLIC, "balance": {"confirmed": 123456789}},
                "address/" + PUBLIC + "/txs?limit=5": {
                    "txs": [{"kind": "tx", "time": 1700000000, "sent": 0, "received": 123456789, "confirmations": 42}]},
            }
            requests = []

            def fixture(route):
                name = route.request.url.removeprefix(API)
                requests.append(name)
                if name not in fixtures:
                    return route.abort()
                route.fulfill(json=fixtures[name])

            if not live:
                ctx.route(API + "**", fixture)
            page.goto(endpoint)
            expect(page.locator("#state")).to_have_class("net live", timeout=15000)
            page.screenshot(path=OUT / "chrome-start.png")
            page.locator("#entry").fill(PUBLIC[:-1] + "z")
            page.locator("#watch button").click()
            expect(page.locator("#notice")).to_contain_text("valid mainnet")
            assert all(r == "info" for r in requests)
            page.locator("#entry").fill(PUBLIC if live else "alex.q")
            page.locator("#watch button").click()
            expect(page.locator(".flow").first).to_be_visible(timeout=15000)
            if not live:
                expect(page.locator("#balance")).to_have_text("1.23456789 QBQ")
                expect(page.locator("#alias")).to_contain_text("alex.q")
            page.screenshot(path=OUT / "chrome-wallet.png")
            page.locator("#privacy").click()
            expect(page.locator("#balance")).to_contain_text("••••")
            page.locator("#privacy").click()
            page.locator('[data-tab="card"]').click()
            expect(page.locator("#address")).to_have_text(PUBLIC)
            page.screenshot(path=OUT / "chrome-card.png")
            with page.expect_download() as pending:
                page.locator("#save").click()
            image = pending.value.path().read_bytes()
            assert image.startswith(b"\x89PNG") and int.from_bytes(image[16:20], "big") == 1200
            assert int.from_bytes(image[20:24], "big") == 700
            page.locator('[data-tab="echange"]').click()
            expect(page.locator("#echange")).to_contain_text("Test networks")
            page.screenshot(path=OUT / "chrome-echange.png")
            page.locator('[data-tab="network"]').click()
            expect(page.locator(".country").first).to_be_visible(timeout=15000)
            page.evaluate("document.fonts.ready")
            page.screenshot(path=OUT / "chrome-network.png")
            if live:
                page.screenshot(path=ROOT / "docs/images/chrome.png")
            page.locator("#sound").click()
            expect(page.locator("#sound")).to_have_attribute("aria-pressed", "true")
            page.locator("#sound").click()
            check_link(page, ctx)
            if desktop:
                check_desktop(page, ctx)
            page.reload()
            expect(page.locator(".flow").first).to_be_visible(timeout=15000)
            if not live:
                with ctx.expect_page() as expanded:
                    page.locator("#expand").click()
                other = expanded.value
                expect(other.locator(".flow").first).to_be_visible(timeout=10000)
                fixtures["name/alex"]["state"] = "expired"
                page.locator("#portfolio .refresh").click()
                expect(page.locator("#notice")).to_contain_text("Q-ID changed")
                expect(page.locator("#alias")).not_to_contain_text("alex.q")
                del fixtures["info"]
                page.locator("#portfolio .refresh").click()
                expect(page.locator("#state")).to_have_text("Offline")
                expect(page.locator("#balance")).to_have_text("— QBQ")
            page.locator("#forget").click()
            expect(page.locator("#watch")).to_be_visible()
            if not live:
                expect(other.locator("#watch")).to_be_visible()
                other.close()
            assert "watch" not in page.evaluate("chrome.storage.local.get(null)")
            assert not errors, errors
            print("Chrome checks passed.")
        finally:
            ctx.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", action="store_true", help="Look up one public address and save a real network screenshot.")
    parser.add_argument("--desktop", action="store_true", help="Pair with a temporary local Windows devnet wallet.")
    args = parser.parse_args()
    run(args.live, args.desktop)
