"""Run against a fresh Chrome for Testing profile. No wallet or private data needed."""
import argparse
import base64
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from zipfile import ZipFile
import secrets

from playwright.sync_api import sync_playwright, expect

from build import build, OUT, ROOT

PUBLIC = "qbq1qe7wfuvw08c75nptre74uz8elasvkswut7hhfg4xa9lnwe0edlk8s2xrdwn"
API = "https://api.qubiqoin.com/v1/"


def adaptive_fee(used=0):
    floor = 1 if used + 37207 <= 2058598 else 10 if used + 37207 <= 4117196 else 1000
    return dict(min_relay=1000, dust_threshold=37156,
                adaptive=dict(version=1, used_bytes=used, economy_limit_bytes=2058598,
                              standard_limit_bytes=4117196, frame_bytes=4, incremental=1000,
                              economy=1, standard=10, legacy=1000, min_relay=floor,
                              tier={1: "economy", 10: "standard", 1000: "legacy"}[floor],
                              estimates=dict(next=floor, six=floor, day=floor)))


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
        wallet = Wallet(work, dev=False, network="devnet", dna_p2p=42960, dna_api=42961)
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


def check_wallet(page, fixtures, requests, broadcasts):
    """This test runs only in a temporary profile with every public API call mocked."""
    fixtures["info"] = {"chain_id": "qubiqoin-mainnet-1", "network": "mainnet", "height": 11213, "synced": True,
                        "genesis": "35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d"}
    fixtures["fee"] = {"min_relay": 1000, "dust_threshold": 37156}
    fixtures["name/alex"]["state"] = "active"
    password = secrets.token_urlsafe(24)
    field = page.locator
    field("#onboard [data-page=create]").click()
    field("#newWords").click()
    expect(field("#newPhrase span")).to_have_count(24, timeout=10000)
    words = field("#newPhrase span").all_text_contents()
    field("#quiz").click()
    assert not field("#newPhrase").text_content()
    for challenge in field("#challenge input").all():
        challenge.fill(words[int(challenge.get_attribute("data-index"))])
    field("#password").fill(password)
    field("#repeat").fill(password)
    field("#protect").click()
    expect(field("#pay")).to_be_visible(timeout=30000)
    saved = page.evaluate("chrome.storage.local.get(null)")
    assert password not in json.dumps(saved) and all(w not in json.dumps(saved) for w in words)
    assert len(saved["vault"]["vault"]) == 240
    owner = saved["watch"]["address"]
    assert saved["vault"]["address"] == owner and owner.startswith("qbq1")
    base = "address/" + owner
    fixtures[base] = {"address": owner, "balance": {"confirmed": 200000000}}
    fixtures[base + "/txs?limit=5"] = {"txs": []}
    coin = {"address": owner, "height": 10009, "confirmations": 1205, "spendable_height": 10009,
            "reward": False, "txid": "ab" * 32, "index": 1, "kind": "pay", "value": 200000000}
    fixtures[base + "/utxos?limit=100"] = {"utxos": [coin]}
    field("#portfolio .refresh").click()
    expect(field("#balance")).to_have_text("2.00000000 QBQ")
    expect(field("#pendingNet")).to_be_hidden()
    fixtures[base]["balance"]["unconfirmed"] = 125000000
    expect(field("#pendingNet")).to_contain_text("+1.25000000 QBQ", timeout=9000)
    expect(field("#balance")).to_have_text("2.00000000 QBQ")
    field("#privacy").click()
    expect(field("#pendingNet")).to_be_empty()
    field("#privacy").click()
    fixtures[base]["balance"]["unconfirmed"] = -200
    field("#portfolio .refresh").click()
    expect(field("#pendingNet")).to_contain_text("−0.00000200 QBQ")
    fixtures[base]["balance"]["unconfirmed"] = 0
    field("#portfolio .refresh").click()
    expect(field("#pendingNet")).to_be_empty()
    expect(field("#pendingNet")).to_be_hidden()
    page.screenshot(path=OUT / "chrome-local.png")
    field("#safe").click()
    field("#secret").fill("incorrect")
    field("#reveal button").click()
    expect(field("#notice")).to_contain_text("Incorrect password", timeout=30000)
    assert not field("#backupWords").text_content() and not field("#secret").input_value()
    field("#secret").fill(password)
    field("#reveal button").click()
    expect(field("#backupWords span")).to_have_count(24, timeout=30000)
    assert field("#backupWords span").all_text_contents() == words
    field("#conceal").click()
    assert not field("#backupWords").text_content()
    field("[data-tab=home]").click()
    field("#localActions [data-page=watchOnly]").click()
    field("#entry").fill(PUBLIC)
    field("#watch button").click()
    expect(field("#pay")).to_be_hidden()
    field("#myWallet").click()
    field("#pay").click()
    expect(field("#feeStatus")).to_contain_text("Only Compatible")
    expect(field("#feeRate")).to_have_value("")
    assert field("#feeRate").evaluate("e => Array.from(e.options, o => o.disabled)") == [True, True, True, False]
    field("#feeRate").select_option("1000")
    field("#destination").fill("alex.q")
    field("#amount").fill("1.000000001")
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("eight decimal places")
    field("#amount").fill("1.2")
    genesis = fixtures["info"]["genesis"]
    fixtures["info"]["genesis"] = "00" * 32
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("Mainnet identity")
    fixtures["info"]["genesis"] = genesis
    fixtures[base + "/utxos?limit=100"]["utxos"].append(coin)
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("Duplicate funding output")
    fixtures[base + "/utxos?limit=100"]["utxos"].pop()
    coin["spent"] = True
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("Insufficient")
    coin["spent"] = False
    field("#prepare").click()
    expect(field("#receiver")).to_have_text(PUBLIC)
    expect(field("#reviewRate")).to_have_text("Compatible · 1,000 qubits")
    expect(field("#debit")).to_have_text("1.20037244 QBQ")
    expect(field("#change")).to_have_text("0.79962756 QBQ")
    page.screenshot(path=OUT / "chrome-approval.png")
    fixtures["name/alex"]["target"] = owner
    field("#signPassword").fill(password)
    field("#sign").click()
    expect(field("#notice")).to_contain_text("destination changed")
    fixtures["name/alex"]["target"] = PUBLIC
    coin["value"] += 1
    field("#signPassword").fill(password)
    field("#sign").click()
    expect(field("#notice")).to_contain_text("Available funds or fees changed")
    coin["value"] -= 1
    field("#signPassword").fill("wrong")
    field("#sign").click()
    expect(field("#notice")).to_contain_text("Incorrect password", timeout=30000)
    assert not broadcasts
    field("#signPassword").fill(password)
    field("#sign").click()
    page.wait_for_function("() => !document.getElementById('sign').disabled", timeout=60000)
    assert field("#outcomeTitle").text_content() == "Payment submitted", field("#notice").text_content()
    txid = field("#transaction").text_content()
    assert len(txid) == 64 and broadcasts == [37244]
    assert all(password not in path and not any(w in path for w in words) for path in requests)
    field("#outcome button").click()
    expect(field("#pay")).to_be_disabled()
    page.reload()
    expect(field("#pay")).to_be_disabled()
    for returned_id, main, confirmations, status in [
        (txid, False, 0, "mempool"), (txid, False, 2, "confirmed"),
        ("00" * 32, True, 1, "confirmed"), (txid, True, "1", "confirmed"),
    ]:
        fixtures["tx/" + txid] = {"txid": returned_id, "status": status,
                                   "in_main_chain": main, "confirmations": confirmations}
        field("#portfolio .refresh").click()
        expect(field("#portfolio .refresh")).to_be_enabled()
        expect(field("#pay")).to_be_disabled()
    fixtures["tx/" + txid] = {"txid": txid, "status": "confirmed", "in_main_chain": True, "confirmations": 1}
    expect(field("#pay")).to_be_enabled(timeout=9000)
    expect(field("#pendingTx")).to_be_hidden()
    expect(field("#pendingTx")).to_be_empty()
    assert broadcasts == [37244]

    # The small transfer is always a single ordinary payment plus change.
    # A stale quote must fail both before signing and after a real signature.
    coin.update({"txid": txid, "index": 1, "value": 79962756})
    legacy = fixtures["fee"]
    fixtures["fee"] = adaptive_fee()
    field("#pay").click()
    expect(field("#feeRate")).to_have_value("1")
    expect(field("#feeStatus")).to_contain_text("upgraded relays and miners")
    field("#destination").fill(PUBLIC)
    field("#amount").fill("0.00040000")
    assert field("#payment").evaluate("n => n.scrollWidth <= n.clientWidth")
    page.screenshot(path=OUT / "chrome-fees.png")
    # The smallest payment would fit, but this one needs a change output.
    fixtures["fee"] = adaptive_fee(2058598 - 37207)
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("no longer available")
    expect(field("#feeRate")).to_have_value("1")
    fixtures["fee"] = adaptive_fee()
    fixtures["fee"]["adaptive"]["version"] = 2
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("Invalid fee policy")
    fixtures["fee"] = adaptive_fee()
    field("#amount").fill("0.79962000")
    field("#prepare").click()
    expect(field("#notice")).to_contain_text("Change would be too small")
    field("#amount").fill("0.00040000")
    field("#prepare").click()
    expect(field("#reviewRate")).to_have_text("Economy · 1 qubit")
    expect(field("#fee")).to_have_text("0.00000038 QBQ")
    expect(field("#debit")).to_have_text("0.00040038 QBQ")
    assert field("#approve").evaluate("n => n.scrollWidth <= n.clientWidth")
    assert field("#sign").evaluate("n => n.getBoundingClientRect().bottom <= n.closest('main').getBoundingClientRect().bottom")
    page.screenshot(path=OUT / "chrome-economy.png")
    fixtures["fee"] = legacy
    field("#signPassword").fill(password)
    field("#sign").click()
    expect(field("#notice")).to_contain_text("does not offer low fees")
    fixtures["_quotes"] = [adaptive_fee(), adaptive_fee(2058598)]
    field("#signPassword").fill(password)
    field("#sign").click()
    expect(field("#notice")).to_contain_text("no longer available", timeout=60000)
    assert not fixtures.pop("_quotes") and broadcasts == [37244]
    assert not page.evaluate("chrome.storage.local.get('pending')")
    fixtures["fee"] = adaptive_fee()
    field("#signPassword").fill(password)
    field("#sign").click()
    # A cleared result is different from the previous txid too. Wait for the
    # mocked submission receipt before validating that a new ID was produced.
    expect(field("#outcomeTitle")).to_have_text("Payment submitted", timeout=60000)
    paid = field("#transaction").text_content()
    assert paid != txid and len(paid) == 64 and all(c in "0123456789abcdef" for c in paid)
    assert broadcasts == [37244, 37244]
    fixtures["tx/" + paid] = {"txid": paid, "status": "confirmed", "in_main_chain": True, "confirmations": 1}
    field("#outcome button").click()
    expect(field("#pay")).to_be_enabled(timeout=9000)

    # Simulate a lost relay reply. Pending state must survive a restart and
    # must not be removed by a previous payment's confirmed receipt.
    coin.update({"txid": paid, "index": 1, "value": 79922718})
    fixtures["fee"] = adaptive_fee(2058598)
    field("#pay").click()
    expect(field("#feeStatus")).to_contain_text("Economy is unavailable")
    expect(field("#feeRate")).to_have_value("")
    field("#feeRate").select_option("10")
    field("#destination").fill(PUBLIC)
    field("#amount").fill("0.00040000")
    field("#prepare").click()
    expect(field("#fee")).to_have_text("0.00000373 QBQ")
    field("#editPayment").click()
    expect(field("#feeRate")).to_have_value("10")
    expect(field("#amount")).to_have_value("0.00040000")
    field("#prepare").click()
    expect(field("#reviewRate")).to_have_text("Standard · 10 qubits")
    field("#signPassword").fill(password)
    field("#sign").click()
    expect(field("#outcomeTitle")).to_have_text("Check payment status", timeout=60000)
    second_id = field("#transaction").text_content()
    assert second_id != txid and len(second_id) == 64
    page.reload()
    expect(field("#pay")).to_be_disabled()
    field("#resolve").click()
    field("#confirmId").fill(second_id[-8:])
    field("#release button").click()
    expect(field("#notice")).to_contain_text("five minutes")
    assert broadcasts == [37244, 37244, 37244]
    page.evaluate("chrome.storage.local.clear()")
    page.reload()
    expect(field("#state")).to_have_class("net live", timeout=15000)
    field("#onboard [data-page=restore]").click()
    expect(field("#phrase")).to_be_visible()
    field("#phrase").evaluate("(e,w) => e.value = w", " ".join(words))
    field("#password").fill(password)
    field("#repeat").fill(password)
    field("#protect").click()
    expect(field("#pay")).to_be_visible(timeout=30000)
    restored = page.evaluate("chrome.storage.local.get('vault')")
    assert restored["vault"]["address"] == owner and restored["vault"]["vault"] != saved["vault"]["vault"]
    print("Local creation, encrypted backup, restore, signing, simulated relay and receipt checks passed.")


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
            device_scale_factor=2, reduced_motion="reduce",
            args=[f"--disable-extensions-except={directory}", f"--load-extension={directory}"],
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
            broadcasts = []

            def fixture(route):
                name = route.request.url.removeprefix(API)
                requests.append(name)
                if name == "fee" and fixtures.get("_quotes"):
                    return route.fulfill(json=fixtures["_quotes"].pop(0))
                if name == "market":
                    return route.fulfill(json=dict(version=1, network="mainnet", pair="QBQ/BTC", time=int(time.time()),
                                                   mode="cancel_only", settlement=False, price=None, orders=[], trades=[],
                                                   requests=[], history=[], activity=[], legacy_requests=[]))
                if name == "market/locked":
                    assert route.request.method == "GET" and not route.request.post_data
                    return route.fulfill(status=404, json={"error": "No quote observer in this fixture"})
                if name == "tx":
                    assert route.request.method == "POST"
                    headers = route.request.all_headers()
                    assert headers["origin"] == endpoint.rsplit("/", 1)[0]
                    assert headers["x-qbq-wallet"] == "chrome-v1" and headers["content-type"] == "application/json"
                    assert not any(k in headers for k in ("cookie", "authorization", "referer"))
                    body = route.request.post_data_json
                    assert set(body.keys()) == {"hex"}
                    raw = bytes.fromhex(body["hex"])
                    broadcasts.append(len(raw))
                    # Inspect serialized PAY values without logging signed data.
                    received = int.from_bytes(raw[43:51], "little")
                    change = int.from_bytes(raw[84:92], "little")
                    original = [200000000, 79962756, 79922718][len(broadcasts)-1]
                    assert (received, original - received - change) == [
                        (120000000, 37244), (40000, 38), (40000, 373)][len(broadcasts)-1]
                    submitted = page.evaluate("chrome.storage.local.get('pending')")
                    if len(broadcasts) == 3:
                        return route.abort()
                    return route.fulfill(json={"txid": submitted["pending"]["txid"]})
                if name not in fixtures:
                    return route.abort()
                route.fulfill(json=fixtures[name])

            if not live:
                ctx.route(API + "**", fixture)
            else:
                ctx.route(API + "**", lambda r: r.continue_() if r.request.method == "GET" else r.abort())
            page.goto(endpoint)
            expect(page.locator("#state")).to_have_class("net live", timeout=15000)
            expect(page.locator(".shell")).to_have_css("background-color", "rgb(11, 11, 13)")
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
            expect(page.locator("#news")).to_have_attribute("href", "https://qubiqoin.com/news/")
            expect(page.locator("[data-tab=exchange]")).to_have_text("Exchanger")
            expect(page.get_by_text("Talks", exact=True)).to_have_count(0)
            for theme in ("light", "dark"):
                page.locator("#theme").click()
                page.mouse.move(0, 0)
                expect(page.locator("html")).to_have_attribute("data-theme", theme)
                page.evaluate("async () => document.querySelector('#wordmark').decode()")
                assert page.evaluate("document.querySelector('header').scrollWidth <= document.querySelector('header').clientWidth")
                if theme == "light":
                    page.screenshot(path=OUT / "chrome-light.png")
            page.locator("#privacy").click()
            expect(page.locator("#balance")).to_contain_text("••••")
            page.locator("#privacy").click()
            page.locator('[data-tab="card"]').click()
            expect(page.locator("#address")).to_have_text(PUBLIC)
            assert page.locator("#art").evaluate(
                "node => Array.from(node.getContext('2d').getImageData(2, 2, 1, 1).data.slice(0,3))"
            ) == [11, 11, 13]
            page.screenshot(path=OUT / "chrome-card.png")
            with page.expect_download() as pending:
                page.locator("#save").click()
            image = pending.value.path().read_bytes()
            assert image.startswith(b"\x89PNG") and int.from_bytes(image[16:20], "big") == 1200
            assert int.from_bytes(image[20:24], "big") == 700
            page.locator('[data-tab="exchange"]').click()
            expect(page.locator("#exchange")).to_contain_text("Cancellation only")
            expect(page.locator("#marketStatus")).to_contain_text("Live")
            if not live:
                expect(page.locator("#quotesStatus")).to_have_text("Quotes unavailable")
                expect(page.locator("#quotesBook details")).to_have_count(0)
            page.screenshot(path=OUT / "chrome-exchange.png")
            page.locator('[data-tab="network"]').click()
            expect(page.locator(".country").first).to_be_visible(timeout=15000)
            page.evaluate("document.fonts.ready")
            page.screenshot(path=OUT / "chrome-network.png")
            if live:
                page.screenshot(path=ROOT / "docs/images/chrome.png")
                session = ctx.new_cdp_session(page)
                image = session.send("Page.captureScreenshot", {"format": "webp", "quality": 95})
                (OUT / "chrome-network.webp").write_bytes(base64.b64decode(image["data"]))
                session.detach()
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
            if not live:
                check_wallet(page, fixtures, requests, broadcasts)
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
