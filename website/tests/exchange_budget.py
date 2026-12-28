"""Offline Mainnet terminal, quote and cancellation archive regressions. Run with python website/tests/exchange_budget.py."""
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

SITE = Path(__file__).resolve().parents[1]
ORIGIN = "https://exchange.invalid"
PAGE = ORIGIN + "/exchange/"
API = ORIGIN + "/v1/market"
LOCKED = API + "/locked"
NOW = 1_800_000_000


def row(index, **changes):
    return {
        "id": f"{index:064x}", "maker": "a" * 64, "taker": None,
        "side": "sell", "state": "open", "maker_online_until": None,
        "qbq_qubits": 120_00000000, "btc_sats": 36000,
        "created": NOW - 1800, "updated": NOW - 30 - index, "expires": NOW + 600,
        **changes,
    }


def archive():
    return {
        "version": 1, "network": "mainnet", "pair": "QBQ/BTC", "time": NOW,
        "mode": "cancel_only", "price": None, "settlement": False,
        "history": [], "requests": [], "orders": [], "trades": [],
        "legacy_requests": [row(15, state="matched", taker="b" * 64, updated=NOW - 5,
                                expires=NOW + 5)] + [row(i) for i in range(1, 9)],
        "activity": [row(16, state="cancelled"),
                     row(17, state="expired", created=NOW - 87500,
                         updated=NOW - 86396, expires=NOW - 86396)],
    }


def check(page):
    payload = archive()
    # Older relays have no locked endpoint. They must not break the archive.
    book = {}
    errors = []
    calls = []
    page.on("pageerror", lambda error: errors.append(str(error)))

    def offline(route):
        req = route.request
        if req.method == "GET":
            if req.url == PAGE:
                body = (SITE / "pages/com/echange.html").read_text(encoding="utf-8")
                styles = "".join('<link rel="stylesheet" href="/shared/' + name + '.css">'
                                 for name in ("interface", "exchange-terminal", "quote-chart", "quote-ticket"))
                shell = '<!doctype html><style>*{box-sizing:border-box}body{margin:0}</style>'
                return route.fulfill(content_type="text/html; charset=utf-8", body=shell + styles + body +
                                     '<script type="module" src="/shared/echange.js"></script>')
            if req.url == ORIGIN + "/config.js":
                return route.fulfill(content_type="text/javascript", body=
                                     "export default {api:location.origin,sites:{com:location.origin}}")
            if req.url == ORIGIN + "/assets/brand/qubiqoin-mark-on-dark.svg":
                return route.fulfill(path=SITE.parent / "design/assets/brand/qubiqoin-mark-on-dark.svg",
                                     content_type="image/svg+xml")
            if req.url == API:
                calls.append(req.url)
                return route.fulfill(json=payload)
            if req.url == LOCKED:
                return route.fulfill(json=book, status=200 if book else 404)
            if req.url in {ORIGIN + "/shared/" + name + ".css"
                           for name in ("interface", "exchange-terminal", "quote-chart", "quote-ticket")}:
                return route.fulfill(path=SITE / req.url[len(ORIGIN)+1:], content_type="text/css")
            if req.url in {ORIGIN + "/shared/" + name + ".js"
                           for name in ("api", "market-window", "locked-book", "active-wallets", "echange",
                                        "exchange-terminal", "quote-chart", "quote-ticket")}:
                return route.fulfill(path=SITE / req.url[len(ORIGIN)+1:], content_type="text/javascript")
        errors.append((req.method, req.url))
        return route.abort()

    page.context.route("**/*", offline)
    page.clock.install(time=NOW - 60)
    page.clock.pause_at(NOW)
    page.add_init_script("""window.copies = [];
        Object.defineProperty(navigator, "clipboard", {value: {
          writeText: async text => { window.copies.push(text); }
        }});""")
    page.goto(PAGE)
    loc = page.locator
    signal = loc("#market-signal")
    rows = loc(".archive-entry")
    dialog = loc("#market-details")
    search = loc("#request-search")
    selected = row(15)["id"]
    expect(signal).to_have_attribute("data-mode", "online")
    quotes = loc("#locked-signal")
    expect(quotes).to_have_attribute("data-mode", "offline")
    expect(quotes).to_have_text("Quotes unavailable")
    policy = loc("#quote-policy")
    expect(policy).to_be_visible()
    expect(policy).to_contain_text("Trading is unavailable")
    expect(policy).to_contain_text("Do not send or lock funds")
    expect(loc("#top-traders")).to_contain_text("No verified trades to rank")
    expect(loc("#buyers-list")).to_contain_text("Waiting for deposit checks")
    expect(loc("#top-traders table")).to_have_count(0)
    expect(loc(".xt-terminal")).to_be_visible()
    loc("#requests-title").click()
    expect(search).to_be_hidden()
    loc(".archive-jump").click()
    expect(search).to_be_visible()
    expect(loc("#archive-count")).to_have_text("11 of 11")
    expect(rows).to_have_count(8)
    expect(loc("#archive-page")).to_have_text("1 / 2")
    expect(loc("#previous")).to_be_disabled()
    loc("#next").click()
    expect(rows).to_have_count(3)
    expect(loc("#next")).to_be_disabled()
    expect(loc("#archive-page")).to_have_text("2 / 2")
    loc("#previous").click()
    expect(rows.first).to_have_attribute("href", "#" + selected)
    assert not loc("form, [data-maker], #draft-copy, #swap-mode, #quick-amount, "
                   "#online-only, #market-chart, #draft-budget, #m-price, input[type=password]").count()

    # Search and pagination are local even for records outside the first page.
    for key, count in [("archived", 9), ("cancelled", 1), ("expired", 1), ("all", 11)]:
        tab = loc(f'[data-filter="{key}"]')
        tab.click()
        expect(tab).to_have_attribute("aria-pressed", "true")
        expect(loc("#archive-count")).to_have_text(f"{count} of 11")
    loc("#next").click()
    search.fill("not-an-id")
    expect(rows).to_have_count(0)
    expect(loc("#archive-pager")).to_be_hidden()
    search.fill(selected[-6:].upper())
    expect(rows).to_have_count(1)
    rows.first.click()
    expect(dialog).to_be_visible()
    expect(loc("#detail-state")).to_contain_text("Archived")
    expect(loc("#detail-content")).to_contain_text("120 QBQ")
    expect(loc("#detail-content")).to_contain_text("0.00036 BTC")
    expect(loc("#detail-content")).to_contain_text("b" * 64)
    expect(loc("#request-proof")).to_have_attribute("href", API + "/" + selected)
    loc("#copy-market-id").click()
    loc("#market-link").click()
    assert page.evaluate("copies") == [selected, PAGE + "#" + selected]
    assert len(calls) == 1

    # Simulate a suspended tab skipping the exact expiry and retention second.
    page.clock.fast_forward(7000)
    expect(loc("#detail-state")).to_contain_text("Expired")
    expect(loc("#archive-count")).to_have_text("1 of 10")
    page.keyboard.press("Escape")
    expect(loc("#detail-content")).to_be_empty()
    expect(page).to_have_url(PAGE)
    search.fill("")
    expect(loc("#archive-page")).to_have_text("1 / 2")
    page.evaluate("id => location.hash = id", "f" * 64)
    expect(loc("#market-warning")).to_contain_text("outside the current archive")
    expect(dialog).to_be_hidden()
    page.evaluate("id => location.hash = id", row(1)["id"])
    expect(loc("#selected-id")).to_have_text(row(1)["id"])
    expect(loc("#market-warning")).to_be_hidden()
    loc("#detail-close").click()
    expect(page).to_have_url(PAGE)
    assert loc("#request-proof").get_attribute("href") is None

    def refresh(data, status):
        payload.clear()
        payload.update(data)
        with page.expect_response(API):
            loc("#market-refresh").click()
        expect(loc("#market-refresh")).to_be_enabled()
        expect(signal).to_have_attribute("data-mode", status)

    # An older snapshot still within the freshness window must not undo newer state.
    current = dict(archive(), time=NOW + 7, activity=[], legacy_requests=[row(1)])
    refresh(current, "online")
    expect(rows).to_have_count(1)
    refresh(dict(current, time=NOW + 6), "offline")
    expect(rows).to_have_count(0)
    expect(loc("#market-warning")).to_be_visible()
    refresh(current, "online")
    rows.first.click()
    expect(dialog).to_be_visible()
    # Automatic polling must discard unsafe state even with a detail dialog open.
    payload["trades"] = [row(2)]
    with page.expect_response(API):
        page.clock.fast_forward(8000)
    expect(signal).to_have_attribute("data-mode", "offline")
    expect(dialog).to_be_hidden()
    expect(loc("#detail-content")).to_be_empty()
    expect(rows).to_have_count(0)
    refresh(dict(current, time=NOW + 15, legacy_requests=[]), "online")
    expect(loc("#archive-count")).to_have_text("0 of 0")
    expect(loc("#market-warning")).to_be_hidden()

    def quote_refresh(data, status):
        book.clear()
        book.update(data)
        with page.expect_response(LOCKED):
            loc("#market-refresh").click()
        expect(loc("#market-refresh")).to_be_enabled()
        expect(quotes).to_have_attribute("data-mode", status)

    frame = dict(version=2, network="mainnet", pair="QBQ/BTC", mode="locked_quotes",
                 settlement=False, time=NOW + 15, qbq_ready=True, btc_ready=False, quotes=[])
    quote_refresh(frame, "offline")
    expect(quotes).to_have_text("Bitcoin unavailable")
    bid = dict(id="c" * 64, txid="d" * 64, vout=0, side="buy", owner="03" + "1" * 64,
               btc_sats=32000, qbq_qubits=120_00000000, confirmations=6,
               checked_at=NOW + 15, created=NOW - 1200, expires=NOW + 21, unlock=NOW + 200)
    ask = dict(bid, side="sell", txid="e" * 64, id="f" * 64, btc_sats=36000, owner="2" * 64,
               unlock=bid["created"] + 49 * 86400)
    ready = dict(frame, btc_ready=True, quotes=[ask, bid])
    quote_refresh(dict(ready, quotes=[]), "online")
    expect(loc("#buyers-list")).to_contain_text("No open quotes")
    second_bid = dict(bid, id="1" * 64, vout=1)
    quote_refresh(dict(ready, quotes=[ask, bid, second_bid]), "online")
    loc(".traders-jump").click()
    expect(page).to_have_url(PAGE + "#top-traders")
    expect(loc("#buyers-total")).to_have_text("1 key · 0.00064 BTC locked")
    expect(loc("#buyers-list tbody tr")).to_have_count(1)
    expect(loc("#buyers-list tbody td:nth-child(3)")).to_have_text("2")
    expect(loc("#sellers-total")).to_have_text("1 key · 120 QBQ locked")
    assert bid["owner"] not in loc("#top-traders").inner_html()
    quote_refresh(ready, "online")
    expect(loc("#buyers-total")).to_have_text("1 key · 0.00032 BTC locked")
    expect(loc(".xt-health .xt-status")).to_have_text(["QBQ · Checked", "Bitcoin · Checked"])
    expect(loc(".xt-condition")).to_contain_text("Trading unavailable")
    expect(loc("#locked-sell-count")).to_have_text("1")
    expect(loc("#locked-buy-count")).to_have_text("1")
    expect(loc("#locked-buy .xt-quote")).to_have_attribute("data-id", bid["id"])
    expect(policy).to_be_visible()
    assert policy.bounding_box()["y"] < loc(".xt-terminal").bounding_box()["y"]
    loc("#locked-sell .xt-quote").click()
    detail = loc("#locked-details")
    warning = loc("#locked-warning")
    proof = loc("#locked-proof")
    explorer = loc("#locked-explorer")
    expect(detail).to_be_visible()
    expect(warning).to_be_visible()
    expect(warning).to_contain_text("You cannot buy")
    expect(loc("#locked-content")).to_contain_text("Seller locked120 QBQ")
    expect(loc("#locked-content")).to_contain_text("Asking for0.00036 BTC")
    expect(loc("#locked-identifiers")).to_be_hidden()
    proof.locator("summary").click()
    expect(explorer).to_have_attribute("href", "/explorer/#/tx/" + ask["txid"])
    for text in [ask["txid"], ask["owner"], "0.00000300 BTC", "120 QBQ", "0.00036 BTC"]:
        expect(detail).to_contain_text(text)
    assert not loc("#quotes input[type=password], #quotes form, #quotes [data-sign]").count()
    # A normal poll keeps the user's place and updates the real confirmation count.
    book.update(dict(ready, quotes=[dict(ask, confirmations=7), bid]))
    with page.expect_response(LOCKED):
        page.evaluate("document.getElementById('market-refresh').click()")
    expect(loc("#locked-content")).to_contain_text("7 confirmations")
    expect(explorer).to_be_visible()
    for width in [390, 320, 1280]:
        page.set_viewport_size({"width":width,"height":720})
        assert detail.evaluate("e=>e.scrollWidth<=e.clientWidth+1"), width
    page.keyboard.press("Escape")
    expect(detail).to_be_hidden()
    expect(loc("#locked-identifiers")).to_be_empty()
    quote_search = loc(".xt-search")
    quote_search.fill(bid["id"][:8].upper())
    expect(loc("#locked-sell-count")).to_have_text("0")
    expect(loc("#sellers-list tbody tr")).to_have_count(1)
    expect(loc("#locked-buy-count")).to_have_text("1")
    quote_search.press("Enter")
    expect(detail).to_be_visible()
    expect(warning).to_contain_text("You cannot sell")
    expect(loc("#locked-content")).to_contain_text("Buyer locked0.00032 BTC")
    expect(loc("#locked-content")).to_contain_text("Asking for120 QBQ")
    expect(loc("#locked-identifiers")).to_be_hidden()
    proof.locator("summary").click()
    expect(explorer).to_be_hidden()
    assert explorer.get_attribute("href") is None
    expect(detail).to_contain_text(bid["owner"])
    loc("#locked-close").click()
    quote_search.fill("")
    expect(loc("#locked-sell-count")).to_have_text("1")
    # One ticket and the same active quote book survive breakpoint and feed changes.
    panel = loc(".xt-ticket")
    expect(panel).to_be_visible()
    expect(loc(".xt-chart")).to_be_visible()
    expect(panel.get_by_role("link", name="Why trading is unavailable")).to_have_attribute("href", "#pricing")
    expect(panel.get_by_role("button", name="Asks", exact=True)).to_have_attribute("aria-pressed", "true")
    expect(panel.get_by_role("button", name="Bids", exact=True)).to_have_attribute("aria-pressed", "false")
    assert not panel.locator("form, [type=password], [type=submit], select").count()
    panel.locator(".xtt-best").click()
    expect(panel.get_by_label("Amount in QBQ")).to_have_value("120")
    expect(panel.get_by_label("Total in BTC")).to_have_value("0.00036")
    panel.get_by_role("button", name="Find quotes", exact=True).click()
    panel.get_by_role("button", name="View matching quote", exact=True).click()
    expect(warning).to_contain_text("You cannot buy")
    expect(detail).to_contain_text(ask["owner"])
    loc("#locked-close").click()
    panel.get_by_role("button", name="Bids", exact=True).click()
    panel.get_by_label("Amount in QBQ").fill("120")
    panel.get_by_role("button", name="View matching quote").click()
    expect(warning).to_contain_text("You cannot sell")
    expect(detail).to_contain_text(bid["owner"])
    loc("#locked-close").click()
    panel.get_by_role("button", name="Asks", exact=True).click()
    panel.locator(".xtt-best").click()
    panel.get_by_role("button", name="Calculator", exact=True).click()
    expect(panel.get_by_label("Quote lifetime")).to_have_count(0)
    for width in [1780, 1280, 1024, 768, 390, 320]:
        page.set_viewport_size({"width":width,"height":900})
        assert loc("#quotes").evaluate("e=>e.scrollWidth<=e.clientWidth+1"), width
        assert loc("#top-traders").evaluate("e=>e.scrollWidth<=e.clientWidth+1"), width
        if width >= 1280:
            boxes = [loc(cls).bounding_box() for cls in [".xt-chart",".xt-book",".xt-ticket"]]
            assert boxes[0]["x"] < boxes[1]["x"] < boxes[2]["x"], boxes
    page.set_viewport_size({"width":1280,"height":900})
    usd = panel.get_by_role("button", name="USD", exact=True)
    good = dict(version=1, pair="BTC/USD", cents=5_000_000, at=NOW + 15, sources=["bitstamp","kraken"])
    frame_archive = dict(current,time=NOW + 15,legacy_requests=[])
    refresh(dict(frame_archive,fx=good), "online")
    expect(usd).to_be_enabled()
    usd.click()
    expect(panel.get_by_label("Total in USD")).to_have_value("18")
    panel.get_by_role("button", name="BTC", exact=True).click()
    expect(panel.get_by_label("Total in BTC")).to_have_value("0.00036")
    expect(panel.get_by_label("Quote lifetime")).to_have_count(0)
    for bad in [dict(good,at=NOW-130),dict(good,sources=["kraken","kraken"]),dict(good,at=NOW+16)]:
        refresh(dict(frame_archive,fx=bad),"online")
        expect(usd).to_be_disabled()
    quote_refresh(dict(ready, time=NOW + 16), "online")
    loc("#locked-sell .xt-quote").click()
    expect(detail).to_be_visible()
    # Polling must clear both the book and any open quote modal on rollback.
    book.update(ready)
    with page.expect_response(LOCKED):
        page.evaluate("document.getElementById('market-refresh').click()")
    expect(quotes).to_have_attribute("data-mode", "offline")
    expect(detail).to_be_hidden()
    expect(loc("#locked-content")).to_be_empty()
    expect(loc("#locked-identifiers")).to_be_empty()
    expect(loc("#quotes .xt-quote")).to_have_count(0)
    expect(loc("#top-traders table")).to_have_count(0)
    expect(loc("#buyers-total")).to_have_text("Unavailable")
    quote_refresh(dict(ready, time=NOW + 16), "online")
    page.clock.fast_forward(7200)
    expect(quotes).to_have_attribute("data-mode", "offline")
    expect(loc("#quotes .xt-quote")).to_have_count(0)
    expect(loc("#top-traders table")).to_have_count(0)
    expect(signal).to_have_attribute("data-mode", "online")
    assert not errors, errors


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch()
        try:
            check(browser.new_page(service_workers="block"))
        finally:
            browser.close()
