"""Offline desktop ticket checks. Run with python website/tests/quote_ticket.py."""
from pathlib import Path
import re

from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "apps/qubiqoin-wallet/ui"
SHARED = ROOT / "website/shared"
ASSETS = ROOT / "design/assets"
ORIGIN = "https://wallet.invalid"


def check(page):
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    # Use the wallet's CSS order and fonts. The original failure only appeared
    # with a populated balance in a narrow panel beside the book.
    styles = re.findall(r'<link rel="stylesheet" href="([^"]+)">', (UI / "index.html").read_text("utf-8"))
    files = {ORIGIN + "/ui/quote-ticket.js": SHARED / "quote-ticket.js"}
    for path in styles:
        name = path.split("/", 2)[2]
        folder = ASSETS if path.startswith("/assets/") else UI if (UI / name).exists() else SHARED
        files[ORIGIN + path] = folder / name
    for font in (ASSETS / "fonts").glob("*.woff2"):
        files[ORIGIN + "/assets/fonts/" + font.name] = font

    def offline(route):
        url = route.request.url
        if url == ORIGIN + "/":
            links = "".join(f'<link rel="stylesheet" href="{path}">' for path in styles)
            return route.fulfill(content_type="text/html", body='<!doctype html><html data-theme="dark">' + links + """
                <main id="market-archive"><section class="locked-book"><div class="xt-terminal">
                <div class="xt-surface xt-ticket-host"></div></div></section></main>
                <script type="module">
                import {createQuoteTicket} from "/ui/quote-ticket.js";
                window.calls = [];
                // Older hosts may still pass both callbacks. The calculator must ignore them.
                const ticket = createQuoteTicket({onList: d => calls.push(["list",d]),
                  onInspect: q => calls.push(["inspect",q.id])});
                document.querySelector(".xt-ticket-host").append(ticket.root);
                const data = {ready:true, fxCents:5000000, balanceBTC:100000, balanceQBQ:1500000000,
                  rows: [
                    {side:"sell", id:"ask", qbq_qubits:500000000000, btc_sats:99751},
                    {side:"sell", id:"four", qbq_qubits:400000000, btc_sats:4143},
                    {side:"buy", id:"bid", qbq_qubits:1499999999, btc_sats:50000}
                  ],
                  balanceMaxBTC:99751, balanceMaxQBQ:1499999999, onFund:d => calls.push(["fund",d])};
                window.refresh = changes => ticket.update({...data,...changes});
                refresh();
                </script>""")
        if url in files:
            return route.fulfill(path=files[url])
        errors.append(url)
        return route.abort()

    page.route("**/*", offline)
    page.goto(ORIGIN)
    page.evaluate("document.fonts.ready")
    ticket = page.locator(".xt-ticket")
    amount = ticket.get_by_label("Amount in QBQ")
    btc = ticket.get_by_label("Total in BTC")

    def button(name):
        return ticket.get_by_role("button", name=name, exact=True)

    def check_read_only():
        for label in ["Review lock", "List existing lock", "Reserve both quotes", "Buy QBQ", "Sell QBQ"]:
            expect(button(label)).to_have_count(0)
        expect(ticket.get_by_label("Quote lifetime")).to_have_count(0)
        assert not ticket.locator("form, [type=password], [type=submit]").count()

    view = button("View matching quote")
    maximum = button("Max")
    check_read_only()
    expect(button("Calculator")).to_have_attribute("aria-pressed", "true")
    expect(button("Asks")).to_have_attribute("aria-pressed", "true")
    expect(view).to_have_count(0)
    amount.fill("5000")
    for width, zoom in [(396, 1), (302, 1.25), (244, 1.5), (302, 2)]:
        page.locator("#market-archive").evaluate("""(node,[w,z]) => {
            node.style.width = w + "px";
            node.style.zoom = z;
            node.style.overflowWrap = 'anywhere';
        }""", [width, zoom])
        maximum.click()
        expect(btc).to_have_value("0.00099751")
        # A line break inside a button can leave scrollWidth unchanged.
        assert maximum.evaluate("""button => {
            const text = document.createRange();
            text.selectNodeContents(button);
            const box = button.getBoundingClientRect(), label = text.getBoundingClientRect();
            return text.getClientRects().length === 1 && box.left < label.left && box.right > label.right &&
                button.offsetWidth >= 48 && button.offsetHeight >= 32 &&
                button.previousElementSibling.getBoundingClientRect().right < box.left;
        }"""), (width, zoom)
        assert ticket.evaluate("e=>e.scrollWidth <= e.clientWidth + 1"), (width, zoom)
    page.locator("#market-archive").evaluate("e=>e.removeAttribute('style')")
    for percent, expected in [(10, "0.00009975"), (30, "0.00029925"), (50, "0.00049875"),
                              (75, "0.00074813"), (100, "0.00099751")]:
        button(f"{percent}%").click()
        expect(btc).to_have_value(expected)
    button("USD").click()
    expect(ticket.get_by_label("Total in USD")).to_have_value("49.8755")
    assert page.evaluate("calls") == []
    view.click()
    assert page.evaluate("calls") == [["inspect", "ask"]]
    # A change in spendable balance cannot rewrite a calculation or authorize funding.
    page.evaluate("refresh({balanceMaxBTC:99750})")
    expect(ticket.get_by_text("Above the available budget.")).to_be_visible()
    expect(ticket.get_by_label("Total in USD")).to_have_value("49.8755")
    page.evaluate("refresh({balanceMaxBTC:0})")
    expect(maximum).to_have_count(0)
    page.evaluate("refresh({balanceMaxBTC:null,balanceBTC:null})")
    expect(maximum).to_have_count(0)
    expect(view).to_be_enabled()
    page.evaluate("refresh({busy:true})")
    expect(view).to_be_disabled()
    page.evaluate("refresh()")
    button("BTC").click()
    button("Bids").click()
    maximum.click()
    expect(amount).to_have_value("14.99999999")
    expect(btc).to_have_value("")
    btc.fill("0.0005")
    check_read_only()
    view.click()
    button("Find quotes").click()
    button("Asks").click()
    amount.fill("4")
    btc.fill("0.00004143")
    check_read_only()
    view.click()
    # On stale, missing or owned offers, an exact match must disappear.
    page.evaluate("refresh({ready:false})")
    expect(button("Quotes unavailable")).to_be_disabled()
    page.evaluate("refresh({rows:[]})")
    expect(button("No exact match")).to_be_disabled()
    page.evaluate("refresh({owned:['four']})")
    expect(button("No exact match")).to_be_disabled()
    assert page.evaluate("calls") == [["inspect", "ask"], ["inspect", "bid"], ["inspect", "four"]]
    assert not errors, errors


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch()
        try:
            check(browser.new_page(service_workers="block"))
        finally:
            browser.close()
