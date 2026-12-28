"""Offline-only Chrome archive checks with disposable keys and a loopback relay."""
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from zipfile import ZipFile

from playwright.sync_api import sync_playwright, expect

from build import build, OUT, ROOT


def locked_feed(stale=False):
    now = int(time.time())
    bid = dict(id="1" * 64, txid="2" * 64, side="buy", owner="03" + "a" * 64, vout=1,
               qbq_qubits=120_00000000, btc_sats=32000, created=now-3600, expires=now+3600,
               unlock=now+7200, checked_at=now-31 if stale else now, confirmations=7)
    ask = dict(bid, id="3" * 64, txid="4" * 64, side="sell", owner="b" * 64, btc_sats=36000,
               unlock=bid["created"] + 49 * 86400, confirmations=6)
    return dict(version=2, network="mainnet", pair="QBQ/BTC", mode="locked_quotes",
                settlement=False, time=now, qbq_ready=True, btc_ready=True, quotes=[bid, ask])


def fixture(work, password):
    # Never package this helper. It seeds old on-disk records before startup.
    path = os.environ.get("QBQ_MARKET_FIXTURE_BIN")
    command = [path] if path else ["cargo", "run", "--offline", "--locked", "--quiet", "--release",
                                  "--example", "market_fixture", "--target-dir", str(ROOT / "target")]
    data = json.loads(subprocess.check_output(command, cwd=Path(__file__).resolve().parent / "engine",
                                             input=(password + "\n").encode()))
    book = work / "book"
    book.mkdir()
    for request_id, record in data["records"].items():
        assert re.fullmatch("[0-9a-f]{64}", request_id)
        (book / (request_id + ".json")).write_text(json.dumps(record), encoding="utf8")
    return data


class Relay:
    def __init__(self, work):
        binary = ROOT / "target/release" / ("qubiqoin-market.exe" if os.name == "nt" else "qubiqoin-market")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        env = dict(os.environ, QBQ_MARKET_DATA=str(work / "book"), QBQ_MARKET_PORT=str(self.port))
        env.pop("QBQ_MARKET_FX", None)
        self.process = subprocess.Popen([os.environ.get("QBQ_MARKET_BIN", binary)], env=env,
                                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.posts, self.errors = [], []
        self.lose = self.corrupt = self.inconsistent = self.stale_quotes = False

    def api(self, path="market", payload=None):
        assert re.fullmatch(r"market(?:/[0-9a-f]{64})?", path)
        assert self.process.poll() is None
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=8)
        try:
            conn.request("POST" if payload else "GET", "/v1/" + path, payload,
                         {"Content-Type": "application/json", "X-QBQ-Wallet": "chrome-v1"})
            res = conn.getresponse()
            data = json.loads(res.read())
            assert res.status == 200, (res.status, data.get("error"))
            return data
        finally:
            conn.close()

    def route(self, route):
        req = route.request
        path = req.url.removeprefix("https://api.qubiqoin.com/v1/")
        if req.method == "POST":
            assert path == "market"
            headers = req.all_headers()
            assert headers["origin"].startswith("chrome-extension://")
            assert headers["content-type"] == "application/json" and headers["x-qbq-wallet"] == "chrome-v1"
            assert not any(k in headers for k in ("cookie", "authorization", "referer"))
            assert set(req.post_data_json) == {"action", "key", "ml", "slh"}
            assert req.post_data_json["action"]["kind"] == "cancel"
            self.posts.append(req.post_data)
            result = self.api(path, req.post_data)
            if self.lose:
                self.lose = False
                return route.abort()
            return route.fulfill(json=result)
        if req.method != "GET":
            return route.abort()
        if path == "market/locked":
            assert not req.post_data
            assert not any(k in req.all_headers() for k in ("cookie", "authorization", "referer"))
            # Never forward the book lookup to a live node or the real relay.
            return route.fulfill(json=locked_feed(self.stale_quotes))
        if path.startswith("market"):
            obj = self.api(path)
            if self.corrupt and path.startswith("market/"):
                sig = obj["publish"]["ml"]
                obj["publish"]["ml"] = ("a" if sig[0] != "a" else "b") + sig[1:]
            if self.inconsistent and path == "market":
                obj["price"] = {"satsPerQbq": 1250, "confidence": 85}
            return route.fulfill(json=obj)
        if path == "info":
            return route.fulfill(json={"network": "mainnet", "chain_id": "qubiqoin-mainnet-1", "height": 1, "synced": True})
        return route.abort()


def profile(browser, work, relay, name, wallet=None, wide=False):
    extension = work / "extension"
    ctx = browser.launch_persistent_context(
        user_data_dir=str(work / name), headless=True, channel="chromium",
        executable_path=browser.executable_path,
        viewport=dict(width=1240, height=940) if wide else dict(width=396, height=590),
        args=[f"--disable-extensions-except={extension}", f"--load-extension={extension}"],
    )
    ctx.route("https://**/*", relay.route)
    ctx.route("http://**/*", lambda route: route.abort())
    worker = ctx.service_workers[0] if ctx.service_workers else ctx.wait_for_event("serviceworker")
    if wallet:
        worker.evaluate("v => chrome.storage.local.set({vault:v,watch:{address:v.address,name:''}})", wallet)
    p = ctx.new_page()
    p.on("pageerror", lambda error: relay.errors.append(str(error)))
    p.goto(worker.url.rsplit("/", 1)[0] + "/wallet.html#exchange")
    expect(p.locator("#marketStatus")).to_contain_text("Live", timeout=12000)
    expect(p.locator("#quotesStatus")).to_contain_text("Quotes ·")
    expect(p.locator("#quotesBook details")).to_have_count(2)
    expect(p.locator("#quotesBook button, #quotesBook input, #quotesBook a")).to_have_count(0)
    if wide:
        expect(p.locator("#quotesBook")).to_be_hidden()
        expect(p.locator("#quotesTerminal .xt-chart")).to_be_visible()
        expect(p.locator("#quotesTerminal .xt-quote")).to_have_count(2)
        expect(p.locator("#quotesTerminal .xt-ticket")).to_be_visible()
        expect(p.locator("#quotesTerminal .xt-ticket .xtt-action:visible")).to_have_count(1)
        expect(p.locator("#quotesTerminal a")).to_have_attribute("href", "#pricing")
        expect(p.locator("#quotesTerminal form, #quotesTerminal input[type=password]")).to_have_count(0)
    else:
        expect(p.locator("#quotesTerminal .xt-terminal")).to_have_count(0)
        expect(p.locator("#quotesBook")).to_be_visible()
    expect(p.locator("#exchange")).to_contain_text("Cancellation only")
    expect(p.locator("#marketPublish,#marketQuick,#marketPrice,[data-market=publish]")).to_have_count(0)
    assert p.evaluate("Array.from(document.querySelectorAll('main,#exchange')).every(e=>e.scrollWidth<=e.clientWidth)")
    return p


def sign(page, password):
    page.check("#marketAgree")
    page.fill("#marketPassword", password)
    page.click("#marketApprove")
    expect(page.locator("#marketPassword")).not_to_have_value(password)
    expect(page.locator("#marketNotice")).not_to_contain_text("Verifying", timeout=35000)


def exercise(browser, work, relay, data, password):
    a = profile(browser, work, relay, "popup", data["seller"])
    b = profile(browser, work, relay, "tab", data["buyer"], wide=True)
    expect(a.locator("#marketList .mx-item")).to_have_count(2)
    expect(b.locator("#marketList .mx-item")).to_have_count(1)
    b.locator("#locked-sell .xt-quote").click()
    expect(b.locator("#quoteInspect")).to_be_visible()
    expect(b.locator("#quoteFacts")).to_contain_text("4" * 64)
    b.keyboard.press("Escape")
    plan = b.locator("#quotesTerminal .xt-ticket")
    plan.get_by_role("button", name="Quick Swap").click()
    plan.get_by_role("button", name="Use best ask").click()
    plan.get_by_role("button", name="Inspect matching quote").click()
    expect(b.locator("#quoteInspect")).to_be_visible()
    expect(b.locator("#quoteInspect")).to_contain_text("Read only")
    b.click("#quoteDone")
    assert not relay.posts
    a.click("#quotesSell summary")
    expect(a.locator("#quotesSell dl")).to_contain_text("4" * 64)
    expect(a.locator("#quotesBuy summary")).to_contain_text("0.00032000")
    relay.stale_quotes = True
    b.click("#marketRefresh")
    expect(b.locator("#quotesTerminal .xt-quote")).to_have_count(0)
    expect(plan.get_by_role("button", name="Quotes unavailable")).to_be_disabled()
    a.click("#marketRefresh")
    expect(a.locator("#quotesBook details")).to_have_count(0)
    expect(a.locator("#marketList .mx-item")).to_have_count(2)
    relay.stale_quotes = False
    b.click("#marketRefresh")
    expect(b.locator("#quotesTerminal .xt-quote")).to_have_count(2)
    a.click("#marketRefresh")
    expect(a.locator("#quotesBook details")).to_have_count(2)
    assert not relay.posts
    b.click("[data-market=archive]")
    b.locator("#marketList .mx-item").filter(has_text="open").click()
    expect(b.locator("#marketProceed")).to_have_count(0)
    b.click("#marketReview .mx-back")

    # A v1 feed claiming a price disables actions until a valid refresh.
    relay.inconsistent = True
    a.click("#marketRefresh")
    expect(a.locator("#marketStatus")).to_contain_text("Stale")
    expect(a.locator("#marketList .mx-item")).to_have_count(0)
    expect(a.locator("#quotesBook details")).to_have_count(2)
    relay.inconsistent = False
    a.click("#marketRefresh")
    expect(a.locator("#marketStatus")).to_contain_text("Live")

    # Even a genuine legacy publication in storage cannot be retried.
    old_id, old = next((k, v) for k, v in data["records"].items() if v["matched"] is None)
    prior = {"owner": data["seller"]["market"], "id": old_id, "message": json.dumps(old["proof"]["publish"])}
    a.evaluate("r => chrome.storage.local.set({marketPending:r})", prior)
    expect(a.locator("#marketPending")).to_contain_text("Previous announcement disabled")
    expect(a.locator("#marketPending")).not_to_contain_text("Retry")
    a.get_by_text("Dismiss local reminder", exact=True).click()
    expect(a.locator("#marketPending")).to_be_hidden()
    assert not relay.posts

    # Reject a changed proof. Then handle a lost cancellation receipt without
    # producing a different nonce or signing a second action.
    a.fill("#marketId", "https://qubiqoin.com/exchange/#" + old_id)
    a.click("#marketLookup button")
    a.click("#marketProceed")
    relay.corrupt = True
    sign(a, password)
    assert not relay.posts
    relay.corrupt = False
    relay.lose = True
    sign(a, password)
    expect(a.locator("#marketPending")).to_contain_text("Unconfirmed cancellation")
    a.reload()
    a.get_by_text("Retry identical cancellation", exact=True).click(timeout=20000)
    expect(a.locator("#marketNotice")).to_contain_text("Request cancelled", timeout=20000)
    assert len(relay.posts) == 2 and relay.posts[0] == relay.posts[1]
    a.click("[data-market=history]")
    a.click("#marketList .mx-item")
    expect(a.locator("#marketDetailState")).to_contain_text("cancelled")
    expect(a.locator("#marketProceed")).to_have_count(0)

    # A matched participant can still cancel with no presence signal or funds.
    b.click("#marketRefresh")
    b.click("[data-market=mine]")
    b.locator("#marketList .mx-item").filter(has_text="matched").click()
    b.click("#marketProceed")
    sign(b, password)
    expect(b.locator("#marketNotice")).to_contain_text("Request cancelled", timeout=20000)
    final = relay.api()
    assert final["mode"] == "cancel_only" and not final["legacy_requests"]
    assert len(final["activity"]) == 2 and all(r["state"] == "cancelled" for r in final["activity"])
    assert len(relay.posts) == 3 and all(password not in message for message in relay.posts)
    assert not relay.errors, relay.errors
    b.context.close()
    a.context.close()


if __name__ == "__main__":
    with TemporaryDirectory(prefix="qbq-local-archive-") as tmp, sync_playwright() as pw:
        root = Path(tmp)
        with ZipFile(os.environ.get("QBQ_CHROME_TEST_ZIP") or build()) as archive:
            archive.extractall(root / "extension")
        password = secrets.token_urlsafe(30)
        data = fixture(root, password)
        server = Relay(root)
        try:
            for _ in range(120):
                try:
                    assert len(server.api()["legacy_requests"]) == 2
                    break
                except ConnectionRefusedError:
                    time.sleep(.1)
            else:
                raise RuntimeError("Loopback relay failed to start")
            if sys.argv[1:] == ["--capture"]:
                for key in ("popup", "tab"):
                    p = profile(pw.chromium, root, server, key, wide=key == "tab")
                    p.click("[data-market=archive]")
                    p.locator("main").evaluate("node=>node.scrollTop=0")
                    p.locator("#exchange h1").evaluate("el=>el.textContent='Exchanger · Sample data'")
                    p.evaluate("document.fonts.ready")
                    p.screenshot(path=OUT / ("chrome-exchange-" + key + ".png"))
                    p.context.close()
                assert not server.posts
            else:
                exercise(pw.chromium, root, server, data, password)
                print("Chrome local archive checks passed.")
        finally:
            server.process.terminate()
            server.process.wait(timeout=5)
