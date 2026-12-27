"""Offline browser regression test. Run with python website/tests/exchange_budget.py."""
from pathlib import Path
import time

from playwright.sync_api import expect, sync_playwright

SITE = Path(__file__).resolve().parents[1]
ORIGIN = "https://exchange.invalid"


def offline(route):
    request = route.request
    if request.method != "GET" or not request.url.startswith(ORIGIN + "/"):
        return route.abort()
    path = request.url[len(ORIGIN):]
    if path == "/":
        body = (SITE / "pages/com/echange.html").read_text(encoding="utf-8")
        # The empty chart reads this gradient stop from the full site's theme.
        html = '<style>:root{--accent-soft:transparent}</style>' + body
        return route.fulfill(content_type="text/html; charset=utf-8", body=html +
                             '<script type="module" src="/shared/echange.js"></script>')
    if path == "/config.js":
        return route.fulfill(content_type="text/javascript", body="export default {api:location.origin}")
    if path == "/v1/market":
        now = int(time.time())
        return route.fulfill(json={
            "version": 1, "network": "mainnet", "pair": "QBQ/BTC", "settlement": False,
            "time": now, "price": None, "requests": [], "activity": [], "orders": [], "trades": [],
            "fx": {"version": 1, "pair": "BTC/USD", "at": now, "cents": 5_000_000,
                   "sources": ["bitstamp", "kraken"]},
        })
    if path in {"/shared/" + name + ".js" for name in
                ("api", "exchange-chart", "market-quote", "order-tools", "echange")}:
        return route.fulfill(path=SITE / path[1:], content_type="text/javascript")
    route.abort()


def check(page):
    page.route("**/*", offline)
    page.add_init_script("""window.copies = [];
        Object.defineProperty(navigator, "clipboard", {value: {
          writeText: async text => { window.copies.push(text); }
        }});""")
    page.goto(ORIGIN)
    budget = page.locator("#draft-budget")
    error = page.locator("#budget-error")
    copy = page.locator("#draft-copy")
    expect(page.locator("#draft-unit-usd")).to_be_enabled()
    page.fill("#draft-amount", "10")
    page.fill("#draft-btc", "0.00100001")
    expect(copy).to_be_enabled()
    for bad in ("0", "-1", "1e5", "21000001", "0.123456789", " "):
        budget.fill(bad)
        expect(copy).to_be_disabled()
        expect(error).to_be_visible()
        copy.dispatch_event("click")
    budget.fill("0.00100001")
    expect(copy).to_be_enabled()
    # Both values display as $50.00. The exact BTC still differs by one sat.
    page.click("#draft-unit-usd")
    expect(page.locator("#draft-usd")).to_have_value("50.00")
    budget.fill("0.001")
    expect(error).to_contain_text("0.00000001 BTC")
    expect(copy).to_be_disabled()
    # A stale button state cannot bypass the check in the click handler.
    copy.evaluate("button => { button.disabled = false; button.click(); }")
    assert page.evaluate("copies") == []
    page.click("#draft-max")
    expect(page.locator("#draft-btc")).to_have_value("0.001")
    expect(page.locator("#draft-amount")).to_have_value("9.99990001")
    expect(error).to_be_hidden()
    copy.click()
    assert page.evaluate("copies") == ["QBQ/BTC buy 9.99990001 QBQ for 0.001 BTC 24h"]
    page.click('[data-maker="sell"]')
    expect(page.locator("#budget-label")).to_have_text("You pay · QBQ budget")
    expect(budget).to_have_value("")
    page.select_option("#draft-lots", "2")
    budget.fill("5")
    expect(copy).to_be_disabled()
    expect(error).to_contain_text("4.99990001 QBQ")
    budget.fill("")
    expect(error).to_be_hidden()
    copy.click()
    assert page.evaluate("copies.at(-1)") == "QBQ/BTC sell 9.99990001 QBQ for 0.001 BTC 24h x2"
    # The selectable text fallback must also disappear after a budget edit.
    page.evaluate("() => { navigator.clipboard.writeText = async () => { throw Error('denied') } }")
    copy.click()
    expect(page.locator("#draft-text")).to_be_visible()
    budget.fill("1")
    expect(page.locator("#draft-text")).to_be_hidden()
    expect(page.locator("#draft-text")).to_be_empty()


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch()
        check(browser.new_page(service_workers="block"))
        browser.close()
