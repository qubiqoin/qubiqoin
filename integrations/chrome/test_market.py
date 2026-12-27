"""Local two-profile integration test. Never sign or broadcast against a public server."""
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


class Relay:
    def __init__(self, work):
        binary = ROOT / "target/release" / ("qubiqoin-market.exe" if os.name == "nt" else "qubiqoin-market")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        env = dict(os.environ, QBQ_MARKET_DATA=str(work / "book"), QBQ_MARKET_PORT=str(self.port))
        self.process = subprocess.Popen([os.environ.get("QBQ_MARKET_BIN", binary)], env=env,
                                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.posts, self.errors = [], []
        self.lose, self.corrupt, self.stale = True, False, False
        self.fx_age = 0
        self.fx_cents = 8_000_000
        self.near_expiry = None
        self.future = False
        self.online_until = None
        self.unconfirmed = 0
        self.balance = 200000001
        self.reads = 0
        self.drop_at = None
        self.price = None

    def api(self, path="market", payload=None):
        assert re.fullmatch(r"market(?:/[0-9a-f]{64})?", path)
        assert self.process.poll() is None
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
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
        api = "https://api.qubiqoin.com/v1/"
        assert req.url.startswith(api)
        path = req.url.removeprefix(api)
        if req.method == "POST":
            assert path == "market"
            headers = req.all_headers()
            assert headers["origin"].startswith("chrome-extension://")
            assert headers["content-type"] == "application/json" and headers["x-qbq-wallet"] == "chrome-v1"
            assert not any(k in headers for k in ("cookie", "authorization", "referer"))
            assert set(req.post_data_json) == {"action", "key", "ml", "slh"}
            self.posts.append(req.post_data)
            result = self.api(path, req.post_data)
            if self.lose:
                self.lose = False
                return route.abort()
            return route.fulfill(json=result)
        assert req.method == "GET"
        if path.startswith("market"):
            obj = self.api(path)
            if self.corrupt and path.startswith("market/"):
                ml = obj["publish"]["ml"]
                obj["publish"]["ml"] = ("a" if ml[0] != "a" else "b") + ml[1:]
            if path == "market":
                obj["fx"] = {"version": 1, "pair": "BTC/USD", "at": int(time.time()) - self.fx_age,
                             "cents": self.fx_cents, "sources": ["kraken", "bitstamp"]}
                if self.price is not None:
                    obj["price"] = self.price
                if self.online_until is not None:
                    for row in obj["requests"] + obj["activity"]:
                        row["maker_online_until"] = self.online_until
            if self.near_expiry and path == "market":
                for row in obj["requests"] + obj["activity"]:
                    # Simulate the final seconds of a valid listing for the UI only.
                    if row["state"] in ("open", "matched"):
                        row.update(created=self.near_expiry - 600, expires=self.near_expiry)
                        if obj["time"] >= self.near_expiry:
                            row.update(state="expired", updated=self.near_expiry, maker_online_until=None)
                obj["requests"] = [r for r in obj["requests"] if r["state"] != "expired"]
            if self.future and path == "market":
                obj["time"] += 86400
            if self.stale and path == "market":
                obj["time"] -= 150
            return route.fulfill(json=obj)
        if path == "info":
            return route.fulfill(json={"network": "mainnet", "chain_id": "qubiqoin-mainnet-1", "height": 1, "synced": True})
        if path.startswith("address/") and "/utxos" in path:
            self.reads += 1
            coin = {"address": path.split("/")[1], "txid": "a"*64, "index": 0, "kind": "pay",
                    "value": 1 if self.drop_at == self.reads else self.balance, "height": 1, "confirmations": 1, "reward": False, "spendable_height": 1}
            return route.fulfill(json={"utxos": [coin, dict(coin, index=1, reward=True)]})
        if path.startswith("address/"):
            return route.fulfill(json={"address": path.split("/")[1], "txs": [],
                                       "balance": {"confirmed": self.balance, "unconfirmed": self.unconfirmed}})
        return route.abort()


def onboard(browser, work, relay, suffix, wide=False):
    extension = work / "extension"
    ctx = browser.launch_persistent_context(
        user_data_dir=str(work / suffix), headless=True, channel="chromium",
        executable_path=browser.executable_path,
        viewport=dict(width=1320, height=900) if wide else dict(width=396, height=590),
        args=[f"--disable-extensions-except={extension}", f"--load-extension={extension}"],
    )
    ctx.route("https://**/*", relay.route)
    worker = ctx.service_workers[0] if ctx.service_workers else ctx.wait_for_event("serviceworker")
    p = ctx.new_page()
    p.on("pageerror", lambda error: relay.errors.append(str(error)))
    p.goto(worker.url.rsplit("/", 1)[0] + "/wallet.html")
    p.click("#onboard [data-page=create]")
    p.click("#newWords")
    expect(p.locator("#newPhrase span")).to_have_count(24)
    words = p.locator("#newPhrase span").all_text_contents()
    p.click("#quiz")
    for challenge in p.locator("#challenge input").all():
        challenge.fill(words[int(challenge.get_attribute("data-index"))])
    password = secrets.token_urlsafe(24)
    p.fill("#password", password)
    p.fill("#repeat", password)
    p.click("#protect")
    expect(p.locator("#pay")).to_be_visible(timeout=30000)
    p.click("[data-tab=exchange]")
    expect(p.locator("#marketStatus")).to_contain_text("Live")
    expect(p.locator("#marketIdentity code")).to_be_visible()
    if wide:
        assert p.locator(".shell").bounding_box()["width"] > 750
    assert fits(p)
    return p, password


def fits(p):
    return p.evaluate("Array.from(document.querySelectorAll('main,#exchange')).every(e=>e.scrollWidth<=e.clientWidth)")


def sign(page, password):
    page.check("#marketAgree")
    page.fill("#marketPassword", password)
    page.click("#marketApprove")
    expect(page.locator("#marketPassword")).not_to_have_value(password)
    expect(page.locator("#marketNotice")).not_to_contain_text("Verifying", timeout=35000)


def buyer_fixture(relay):
    """Disposable external maker. Only the loopback relay sees these messages."""
    engine = Path(__file__).resolve().parent / "engine"
    command = ["cargo", "run", "--offline", "--locked", "--quiet", "--release",
               "--example", "market_fixture", "--target-dir", str(ROOT / "target")]
    with subprocess.Popen(command, cwd=engine, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as buyer:
        for _ in range(2):
            assert relay.api(payload=buyer.stdout.readline())["ok"]
        # The relay timestamps receipt. Sign only after both requests exist.
        pulse, _ = buyer.communicate("published\n", timeout=20)
        assert buyer.returncode == 0
        assert relay.api(payload=pulse)["ok"]


def exercise(browser, work, relay):
    a, first = onboard(browser, work, relay, "popup")
    expect(a.get_by_role("checkbox", name="Online only")).to_be_checked()
    expect(a.locator("#marketQuick")).to_be_visible()
    expect(a.locator("#quickFunded")).to_have_text("0 QBQ")
    expect(a.locator("#quickSizing")).to_be_hidden()
    expect(a.locator("#quickMax")).to_be_hidden()
    a.click("[data-side=sell]")
    a.locator("#quickSizing").get_by_text("30%").click()
    expect(a.locator("#quickAmount")).to_have_value("0.60000000")
    a.locator("#quickSizing").get_by_text("50%").click()
    expect(a.locator("#quickAmount")).to_have_value("1.00000000")
    relay.unconfirmed = -1
    a.click("#quickMax")
    expect(a.locator("#marketNotice")).to_contain_text("pending activity")
    expect(a.locator("#quickAmount")).to_have_value("1.00000000")
    relay.unconfirmed = 0
    a.fill("#quickAmount", "1.00000001")
    a.click("#quickResults .primary")
    expect(a.locator("#marketQbq")).to_have_value("1.00000001")
    a.click("#publishMax")
    expect(a.locator("#marketQbq")).to_have_value("2.00000001")
    a.locator("#publishPercent").press("ArrowLeft")
    expect(a.locator("#marketQbq")).to_have_value("1.98000000")
    a.locator("#publishPercent").press("Home")
    expect(a.locator("#marketQbq")).to_have_value("")
    a.click("[data-offer=buy]")
    expect(a.locator("#publishSizing")).to_be_hidden()
    expect(a.locator("#publishMax")).to_be_hidden()
    expect(a.locator("#marketRate")).to_contain_text("Use QBQ desktop")
    a.fill("#marketQbq", "1")
    a.fill("#marketBtc", "0.0001")
    before = relay.reads
    a.click("#marketPublish .primary")
    expect(a.locator("#marketReview")).to_contain_text("Use QBQ desktop")
    expect(a.locator("#marketApprove")).to_have_count(0)
    assert relay.reads == before
    a.click("#marketReview .mx-back")
    a.click("[data-offer=sell]")
    assert fits(a)
    a.fill("#marketQbq", "1.00000001")
    expect(a.locator("[data-offer=sell]")).to_have_attribute("aria-pressed", "true")
    expect(a.locator("#marketDuration")).to_have_value("24")
    expect(a.locator("#marketDuration option")).to_have_count(8)
    a.select_option("#marketDuration", "720")
    a.fill("#marketBtc", "0.00010001")
    a.click("#totalUsd")
    expect(a.locator("#marketUsd")).to_have_value("8.00")
    a.click("#totalBtc")
    expect(a.locator("#marketBtc")).to_have_value("0.00010001")
    a.click("#totalUsd")
    a.fill("#marketUsd", "8.001")
    expect(a.locator("#marketPublish .primary")).to_be_disabled()
    a.fill("#marketUsd", "8.00")
    expect(a.locator("#marketBtc")).to_have_value("0.00010000")
    relay.fx_cents = 9_000_000
    a.click("#marketRefresh")
    expect(a.locator("#marketFx")).to_contain_text("$90,000.00")
    expect(a.locator("#tradeConversion")).to_contain_text("$80,000.00")
    expect(a.locator("#marketBtc")).to_have_value("0.00010000")
    relay.fx_age = 121
    a.click("#marketRefresh")
    expect(a.locator("#marketPublish .primary")).to_be_disabled()
    expect(a.locator("#marketBtc")).to_have_value("0.00010000")
    relay.fx_age, relay.fx_cents = 0, 8_000_000
    a.click("#marketRefresh")
    expect(a.locator("#marketPublish .primary")).to_be_enabled()
    a.click("#marketPublish .primary")
    expect(a.locator("#marketReview")).to_contain_text("1.00000001 QBQ")
    expect(a.locator("#marketReview")).to_contain_text("30 days")
    deadline = a.locator("#marketReview .mx-expiry-line").inner_text()
    assert fits(a)
    expect(a.locator("#marketReview")).to_contain_text("public node")
    relay.balance = 100000000
    sign(a, first)
    expect(a.locator("#marketNotice")).to_contain_text("Only 1.00000000 QBQ")
    assert not relay.posts
    relay.balance = 200000001
    sign(a, first + "wrong")
    assert not relay.posts
    sign(a, first)
    expect(a.locator("#marketPending")).to_contain_text("Unconfirmed")
    a.reload()
    a.click("[data-tab=exchange]")
    a.get_by_text("Retry identical message", exact=True).click()
    expect(a.locator("#marketNotice")).to_contain_text("Request published", timeout=25000)
    assert len(relay.posts) == 2 and relay.posts[0] == relay.posts[1]
    row = relay.api()["requests"][0]
    assert row["qbq_qubits"] == 100000001 and row["btc_sats"] == 10000
    assert 30 * 86400 - 120 <= row["expires"] - row["created"] <= 30 * 86400
    assert deadline == time.strftime("Expires %Y-%m-%d %H:%M:%S UTC", time.gmtime(row["expires"]))
    assert json.loads(relay.posts[0])["action"]["expires"] == row["expires"]
    a.click("#marketMine .mx-item")
    expect(a.locator("#marketReview a")).to_have_attribute("href", "https://qubiqoin.com/exchange/#" + row["id"])
    expect(a.locator("#marketProceed")).to_have_text("Review cancellation")
    a.click("[data-market=book]")
    expect(a.locator("#quickAvailable")).to_have_text("0 QBQ")
    expect(a.locator("#quickResults .mx-match")).to_have_count(0)
    b, second = onboard(browser, work, relay, "tab", wide=True)
    online = b.get_by_role("checkbox", name="Online only")
    expect(online).to_be_checked()
    expect(b.locator("#marketRequests .mx-item")).to_have_count(0)
    expect(b.locator("#quickAvailable")).to_have_text("0 QBQ")
    expect(b.locator("#quickResults .mx-match")).to_have_count(0)
    expect(b.locator("#quickSummary")).to_contain_text("No matching online sellers")
    online.uncheck()
    b.click("[data-side=sell]")
    expect(b.locator("#marketQuick")).to_contain_text("No matching online buyers")
    b.click("[data-side=buy]")
    # Removing the display filter cannot enable a new match or a recommendation.
    expect(b.locator("#marketRequests .mx-maker")).to_have_attribute("data-state", "Unknown")
    expect(b.locator("#quickAvailable")).to_have_text("0 QBQ")
    expect(b.locator("#quickResults .mx-match")).to_have_count(0)
    b.click("#marketRequests .mx-item")
    expect(b.locator("#marketProceed")).to_be_disabled()
    b.click("[data-market=book]")
    relay.online_until = int(time.time()) + 60
    b.click("#marketRefresh")
    expect(b.locator("#quickAvailable")).to_have_text("1.00000001 QBQ")
    expect(b.locator("#quickFunded")).to_have_text("0 QBQ")
    b.fill("#quickAmount", "1.000000001")
    expect(b.locator("#quickAmount")).to_have_attribute("aria-invalid", "true")
    expect(b.locator("#quickResults")).to_be_empty()
    b.fill("#quickAmount", "1")
    expect(b.locator("#quickResults")).to_contain_text("above your amount")
    b.fill("#quickAmount", "1.00000001")
    expect(b.locator("#quickSummary")).to_contain_text("Exact match")
    expect(b.locator("#quickFrom")).to_have_text("You receive")
    expect(b.locator("#quickOther")).to_have_text("0.0001 BTC")
    expect(b.locator("#marketFx")).to_contain_text("$80,000.00")
    expect(b.locator("#quickSummary")).to_contain_text("≈ $8.00")
    expect(b.locator("#marketRequests")).to_contain_text("$8.00 total")
    expect(b.locator("#marketRequests")).to_contain_text("BTC/QBQ")
    expect(b.locator("#marketRequests")).not_to_contain_text("sat/QBQ")
    relay.online_until = None
    b.click("#marketRefresh")
    expect(b.locator("#marketRequests .mx-maker")).to_have_attribute("data-state", "Unknown")
    online.check()
    expect(b.locator("#quickAvailable")).to_have_text("0 QBQ")
    expect(b.locator("#quickOther")).to_have_text("— BTC")
    expect(b.locator("#marketRequests .mx-item")).to_have_count(0)
    # A request-only feed cannot report a verified price. Hide the entire
    # snapshot and resume only after a valid, fresh response.
    relay.price = {"satsPerQbq": 1250, "confidence": 85}
    b.click("#marketRefresh")
    expect(b.locator("#marketStatus")).to_contain_text("Stale")
    expect(b.locator("#marketPrice")).to_have_text("—")
    expect(b.locator("#marketFx")).to_be_hidden()
    expect(b.locator("#quickFunded")).to_have_text("—")
    expect(b.locator("#marketRequests .mx-item")).to_have_count(0)
    relay.price = None
    relay.online_until = int(time.time()) + 3
    b.click("#marketRefresh")
    expect(b.locator("#marketStatus")).to_contain_text("Live")
    expect(b.locator("#marketConfidence")).to_have_text("No verified price")
    expect(b.locator("#marketRequests .mx-maker")).to_have_attribute("data-state", "Online")
    expect(b.locator("#quickOther")).to_have_text("0.0001 BTC")
    b.get_by_text("Review match", exact=True).click()
    expect(b.locator("#marketReview")).to_contain_text("Use QBQ desktop")
    expect(b.locator("#marketApprove")).to_have_count(0)
    expect(b.locator("#marketMakerState")).to_have_attribute("data-state", "Offline", timeout=5500)
    b.click("[data-market=book]")
    expect(online).to_be_checked()
    expect(b.locator("#marketRequests .mx-item")).to_have_count(0)
    online.uncheck()
    expect(b.locator("#marketRequests .mx-maker")).to_have_attribute("data-state", "Offline")
    expect(b.locator("#quickResults .mx-match")).to_have_count(0)
    expect(b.locator("#quickAvailable")).to_have_text("0 QBQ")
    b.click("#marketRequests .mx-item")
    expect(b.locator("#marketProceed")).to_be_disabled()
    b.click("[data-market=book]")
    relay.online_until = int(time.time()) + 60
    # A stale reference must disappear without changing the BTC terms.
    relay.fx_age = 121
    b.click("#marketRefresh")
    expect(b.locator("#marketFx")).to_be_hidden()
    expect(b.locator("#marketPrice")).to_have_text("—")
    expect(b.locator("#quickSummary")).not_to_contain_text("$")
    expect(b.locator("#marketRequests")).not_to_contain_text("$")
    expect(b.locator("#quickOther")).to_have_text("0.0001 BTC")
    expect(b.locator("#marketStatus")).to_contain_text("Live")
    relay.fx_age = 0
    b.click("#marketRefresh")
    expect(b.locator("#marketFx")).to_be_visible()
    b.click("[data-unit=BTC]")
    expect(b.locator("#quickAmount")).to_have_value("")
    expect(b.locator("#quickAvailable")).to_have_text("0.0001 BTC")
    b.fill("#quickAmount", ".0001")
    expect(b.locator("#quickSummary")).to_contain_text("Exact match")
    expect(b.locator("#quickFrom")).to_have_text("You pay")
    expect(b.locator("#quickOther")).to_have_text("1.00000001 QBQ")
    assert len(relay.posts) == 2 and fits(b)
    b.get_by_text("Review match", exact=True).click()
    expect(b.locator("#marketReview")).to_contain_text(row["maker"])
    expect(b.locator("#marketDetailFx")).to_contain_text("$8.00 total")
    expect(b.locator("#marketApprove")).to_have_count(0)
    # This maker already listed 1.00000001 QBQ. Count the ID only once
    # even though it occurs in both the order book and activity.
    a.click("[data-market=publish]")
    a.click("[data-offer=sell]")
    a.click("#publishMax")
    expect(a.locator("#marketQbq")).to_have_value("1.00000000")
    a.fill("#marketQbq", "1.00000001")
    a.fill("#marketBtc", "0.00010000")
    a.click("#marketPublish .primary")
    sign(a, first)
    expect(a.locator("#marketNotice")).to_contain_text("Only 1.00000000 QBQ")
    assert len(relay.posts) == 2
    a.click("[data-market=mine]")
    a.click("#marketMine .mx-item")
    a.click("#marketProceed")
    relay.unconfirmed = -1
    before = relay.reads
    sign(a, first)
    expect(a.locator("#marketNotice")).to_contain_text("Request cancelled")
    relay.unconfirmed = 0
    assert relay.reads == before and len(relay.posts) == 3
    for publication in relay.posts:
        assert json.loads(publication)["action"]["expires"] == row["expires"]
    assert not any(secret in body for body in relay.posts for secret in (first, second))
    # Updating an older encrypted profile derives only the missing public ID.
    original = a.evaluate("chrome.storage.local.get('vault')")
    a.evaluate("""async () => {const { vault } = await chrome.storage.local.get("vault");
        delete vault.market; await chrome.storage.local.set({vault});}""")
    a.click("[data-market=book]")
    a.click("#marketIdentity button")
    a.fill("#marketPassword", first)
    a.click("#marketApprove")
    expect(a.locator("#marketIdentity code")).to_have_text(original["vault"]["market"], timeout=30000)
    assert a.evaluate("chrome.storage.local.get('vault')") == original and len(relay.posts) == 3
    a.click("[data-market=history]")
    a.click("#marketRefresh")
    expect(a.locator("#marketHistory")).to_contain_text("cancelled")
    expect(a.locator("#marketHistory")).to_contain_text("nothing to refund")
    a.fill("#marketId", "https://qubiqoin.com/echange/#" + row["id"])
    a.click("#marketLookup button")
    expect(a.locator("#marketReview")).to_contain_text("cancelled")
    expect(a.locator("#marketProceed")).to_have_count(0)
    # Two separate signed buy requests produce an exact suggestion on the sell side.
    relay.online_until = None
    buyer_fixture(relay)
    assert len(relay.posts) == 3
    a.click("[data-market=book]")
    a.click("[data-side=sell]")
    a.click("#marketRefresh")
    a.fill("#quickAmount", "3")
    expect(a.locator("#marketOnlineOnly")).to_be_checked()
    expect(a.locator("#quickAvailable")).to_have_text("3 QBQ")
    a.uncheck("#marketOnlineOnly")
    expect(a.locator("#quickSummary")).to_contain_text("Exact amount across 2 requests")
    expect(a.locator("#quickOther")).to_have_text("0.0002 BTC")
    expect(a.locator("#quickResults .mx-match")).to_have_count(2)
    expect(a.locator("#quickFunded")).to_have_text("0 QBQ")
    expect(a.locator("#quickAvailable")).to_have_text("3 QBQ")
    meters = a.locator("#marketRequests .mx-volume")
    expect(meters).to_have_count(2)
    assert sorted(meters.evaluate_all("items => items.map(m => m.value / m.max)")) == [0.5, 1]
    assert fits(a)
    a.locator("#quickResults .mx-match button").first.click()
    expect(a.locator("#marketReview")).to_contain_text("1.00000000 QBQ")
    assert len(relay.posts) == 3
    relay.corrupt = True
    sign(a, first)
    assert len(relay.posts) == 3
    relay.corrupt = False
    # A balance change during signing blocks even a valid signature.
    relay.drop_at = relay.reads + 2
    sign(a, first)
    expect(a.locator("#marketNotice")).to_contain_text("Only 0.00000001 QBQ")
    assert len(relay.posts) == 3
    relay.drop_at = None
    relay.lose = True
    a.get_by_text("Retry identical message", exact=True).click()
    expect(a.locator("#marketNotice")).to_contain_text("No confirmation", timeout=20000)
    assert len(relay.posts) == 4
    # The maker is no longer available for new matches. A verified replay
    # must recover the receipt, without charging the same match twice.
    relay.balance = 100000000
    a.get_by_text("Retry identical message", exact=True).click()
    expect(a.locator("#marketNotice")).to_contain_text("Interest matched", timeout=20000)
    expect(a.locator("#marketMine")).to_contain_text("matched")
    assert len(relay.posts) == 5 and relay.posts[-2] == relay.posts[-1]
    relay.balance = 200000001
    a.click("[data-market=publish]")
    a.click("#publishMax")
    expect(a.locator("#marketQbq")).to_have_value("1.00000001")
    a.click("[data-market=mine]")
    a.locator("#marketMine .mx-item").filter(has_text="matched").click()
    a.click("#marketProceed")
    sign(a, first)
    expect(a.locator("#marketNotice")).to_contain_text("Request cancelled")
    assert len(relay.posts) == 6
    a.click("[data-market=book]")
    a.fill("#quickAmount", "3")
    # A malformed response must not poison the clock for the next valid feed.
    relay.future = True
    a.click("[data-market=book]")
    a.click("#marketRefresh")
    expect(a.locator("#marketStatus")).to_contain_text("Stale")
    expect(a.locator("#marketRequests .mx-item")).to_have_count(0)
    relay.future = False
    relay.near_expiry = int(time.time()) + 3
    a.click("[data-market=book]")
    a.click("#marketRefresh")
    expect(a.locator("#marketRequests .mx-deadline.soon")).to_have_count(1)
    expect(a.locator("#quickAvailable")).to_have_text("0 QBQ")
    expect(a.locator("#quickResults .mx-match")).to_have_count(0)
    relay.near_expiry = None
    relay.stale = True
    a.click("[data-market=publish]")
    a.click("#marketRefresh")
    expect(a.locator("#marketStatus")).to_contain_text("Stale")
    expect(a.locator("#marketPublish .primary")).to_be_disabled()
    a.click("[data-market=book]")
    expect(a.locator("#quickFunded")).to_have_text("—")
    expect(a.locator("#quickAvailable")).to_have_text("—")
    expect(a.locator("#quickResults")).to_be_empty()
    expect(a.locator("#marketRequests .mx-item")).to_have_count(0)
    expect(a.locator("#marketFx")).to_be_hidden()
    assert fits(a) and fits(b)
    assert not relay.errors, relay.errors
    b.context.close()
    a.context.close()


def capture(browser, work):
    """Optional public gallery. Only anonymous GET requests in an empty profile."""
    extension = work / "extension"
    ctx = browser.launch_persistent_context(
        user_data_dir=str(work / "gallery"), headless=True, channel="chromium",
        executable_path=browser.executable_path, viewport=dict(width=396, height=590),
        device_scale_factor=2, reduced_motion="reduce",
        args=[f"--disable-extensions-except={extension}", f"--load-extension={extension}"],
    )

    def public_get(route):
        allow = ("https://api.qubiqoin.com/v1/market", "https://api.qubiqoin.com/v1/info")
        if route.request.method == "GET" and route.request.url in allow:
            return route.continue_()
        return route.abort()

    ctx.route("https://**/*", public_get)
    worker = ctx.service_workers[0] if ctx.service_workers else ctx.wait_for_event("serviceworker")
    p = ctx.new_page()
    p.goto(worker.url.rsplit("/", 1)[0] + "/wallet.html#exchange")
    expect(p.locator("#marketStatus")).to_contain_text("Live", timeout=12000)
    # The live book changes between captures. Keep exact matching checks in exercise().
    expect(p.locator("#marketRequests")).to_contain_text("Requests to sell")
    expect(p.locator("#marketOrders")).to_contain_text("Funded orders")
    for field in ("#quickFunded", "#quickAvailable"):
        expect(p.locator(field)).to_have_text(re.compile(r"^[0-9.,]+ QBQ$"))
    expect(p.locator(".net")).to_have_class(re.compile("live"))
    p.evaluate("document.fonts.ready")
    for key, width, height in [("popup", 396, 590), ("tab", 1240, 940)]:
        p.set_viewport_size(dict(width=width, height=height))
        assert fits(p)
        p.screenshot(path=OUT / ("chrome-exchange-" + key + ".png"))
    ctx.close()


if __name__ == "__main__":
    with TemporaryDirectory(prefix="qbq-local-market-") as tmp, sync_playwright() as pw:
        root = Path(tmp)
        with ZipFile(build()) as archive:
            archive.extractall(root / "extension")
        if sys.argv[1:] == ["--capture"]:
            capture(pw.chromium, root)
            sys.exit(0)
        server = Relay(root)
        try:
            for _ in range(40):
                try:
                    assert not server.api()["requests"]
                    break
                except ConnectionRefusedError:
                    time.sleep(.1)
            exercise(pw.chromium, root, server)
            print("Chrome local market checks passed.")
        finally:
            server.process.terminate()
            server.process.wait(timeout=5)
