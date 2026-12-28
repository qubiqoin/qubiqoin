"""Exercise both sites offline in Chrome. Requires Python Playwright, Node with
node:sqlite, Chrome and the release verifier. Run from any directory:
    python website/dev/preview_checks.py
    python website/dev/preview_checks.py --gallery .local/preview-gallery
The gallery uses test fixtures. Keep it separate from the published screenshots.
Only loopback URLs are allowed. The chat process uses an in-memory test database.
"""
import argparse
import pathlib
import secrets
import subprocess
import threading

from playwright.sync_api import expect, sync_playwright

import mock_api
import serve

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = serve.PREVIEW / "web-checks"
PORTS = {"com": 40921, "org": 48012}
API = 48727


def origin(site):
    return f"http://127.0.0.1:{PORTS[site]}"


def check_talks_actions(tab, username):
    """Use the in-memory server so replies and reaction counts survive a refresh."""
    viewport = tab.viewport_size
    tab.set_viewport_size({"width": 390, "height": 844})
    rows = tab.locator("#messages .talk-row")
    original = rows.first
    message = tab.locator("#message")
    picker = original.locator(".talk-reaction-picker")
    add = original.get_by_role("button", name="Add reaction", exact=True)
    thumb = picker.get_by_role("button", name="👍", exact=True)
    count = original.get_by_role("button", name="👍 1", exact=True)
    expect(picker).to_have_count(0)
    expect(original.get_by_role("button", name="👍", exact=True)).to_have_count(0)
    add.click()
    expect(thumb).to_be_visible()
    expect(add).to_have_attribute("aria-expanded", "true")
    assert picker.evaluate("""el => {
        const box = el.getBoundingClientRect();
        return box.left >= -1 && box.right <= innerWidth + 1 && box.top >= -1 &&
            box.bottom <= innerHeight + 1 && document.documentElement.scrollWidth <= innerWidth;
    }""")
    tab.keyboard.press("Escape")
    expect(picker).to_have_count(0)
    expect(add).to_have_attribute("aria-expanded", "false")
    expect(add).to_be_focused()
    add.click()
    message.click()
    expect(picker).to_have_count(0)
    add.click()
    thumb.click()
    expect(count).to_be_visible()
    expect(picker).to_have_count(0)
    count.click()
    expect(count).to_have_count(0)
    add.click()
    thumb.click()
    expect(count).to_be_visible()

    handle = "@" + username
    message.fill("Hello ")
    original.locator(".post-author").get_by_text(handle, exact=True).click()
    expect(message).to_have_value("Hello " + handle + " ")
    expect(message).to_be_focused()
    options = tab.locator("#talkMentions [role=option]")
    message.fill("Ask @brow")
    expect(options).to_have_count(1)
    expect(options.first).to_contain_text(handle)
    message.press("Escape")
    expect(options.first).to_be_hidden()
    expect(message).to_have_value("Ask @brow")
    message.fill("Ask @browser_")
    expect(options.first).to_be_visible()
    # A held Enter accepts the name once. It cannot publish the draft.
    tab.keyboard.down("Enter")
    tab.keyboard.down("Enter")
    tab.keyboard.up("Enter")
    expect(message).to_have_value("Ask " + handle + " ")
    expect(rows).to_have_count(1)

    # Mentioning does not set replyTo, and replying does not replace a draft.
    expect(tab.locator("#composer .talk-quote")).to_be_hidden()
    message.fill("One two")
    message.evaluate("el => el.setSelectionRange(4, 4)")
    original.get_by_role("button", name="Mention " + handle, exact=True).click()
    expect(message).to_have_value("One " + handle + " two")
    message.fill("@aaa @bbb @ccc @ddd ")
    original.get_by_role("button", name="Mention " + handle, exact=True).click()
    expect(tab.locator("#roomError")).to_contain_text("four mentions")
    expect(message).to_have_value("@aaa @bbb @ccc @ddd ")
    message.fill("Thanks ")
    original.get_by_role("button", name="Reply", exact=True).click()
    tab.locator("#composer .talk-quote").get_by_role("button", name="Cancel").click()
    expect(message).to_have_value("Thanks ")
    original.get_by_role("button", name="Reply", exact=True).click()
    expect(message).to_have_value("Thanks ")
    expect(tab.locator("#composer .talk-quote")).to_contain_text("<b>only</b>")
    original.get_by_role("button", name="Mention " + handle, exact=True).click()
    expect(message).to_have_value("Thanks " + handle + " ")
    tab.keyboard.insert_text("<i>again</i>")
    reply = "Thanks " + handle + " <i>again</i>"
    original_id = int(original.get_attribute("data-id"))
    with tab.expect_response(lambda r: r.url == origin("com") + "/api/talks/messages"
                             and r.request.method == "POST") as sent:
        tab.click("#post")
    assert sent.value.ok and sent.value.request.post_data_json == {"text": reply, "replyTo": original_id}
    expect(rows).to_have_count(2)
    expect(rows.last.locator(".talk-excerpt")).to_contain_text("<b>only</b>")
    body = rows.last.locator("p")
    expect(body).to_have_text(reply)
    expect(body.locator(".talk-mention-self")).to_have_text(handle)
    expect(body.locator("i")).to_have_count(0)
    expect(message).to_have_value("")
    expect(tab.locator("#composer .talk-quote")).to_be_hidden()
    tab.set_viewport_size(viewport)


def check(browser, gallery):
    fx = mock_api.api_for("running").fixture()
    errors = []
    context = browser.new_context(viewport={"width": 1440, "height": 980}, locale="en-US", color_scheme="light")
    context.route("**/*", lambda r: r.continue_() if r.request.url.startswith("http://127.0.0.1:") else r.abort())
    tab = context.new_page()
    tab.set_default_timeout(8000)
    tab.on("pageerror", lambda error: errors.append(str(error)))
    def record_error(msg):
        if msg.type != "error":
            return
        # A transaction ID and a block hash share the same format. The explorer
        # checks for a block first and routes to the transaction on a 404.
        if "404" in msg.text and msg.location["url"] == f"http://127.0.0.1:{API}/v1/block/{fx['tx_data']}":
            return
        errors.append((msg.text, msg.location["url"]))

    tab.on("console", record_error)

    def visit(path, site="com", theme="dark", selector=None):
        tab.goto(origin(site) + path, wait_until="load")
        tab.evaluate("(t) => window.qbqSetTheme(t, true)", theme)
        tab.wait_for_selector(".qbq-loader", state="hidden")
        assert tab.locator("h1").count() == 1
        if selector:
            tab.locator(selector).first.wait_for()
        tab.wait_for_timeout(350)
        tab.evaluate("document.fonts.ready")
        assert tab.evaluate("document.documentElement.scrollWidth <= innerWidth"), path

    def photo(name, target=None):
        if not gallery:
            return
        if target:
            tab.locator(target).first.evaluate("el => el.scrollIntoView({block:'start', behavior:'instant'})")
        tab.wait_for_timeout(550)
        tab.screenshot(path=gallery / (name + ".png"), animations="disabled")
        print("captured", name, flush=True)

    # A fresh visit starts dark on either origin, including when the OS uses light.
    for site in ("com", "org"):
        tab.goto(origin(site) + "/", wait_until="load")
        expect(tab.locator("html")).to_have_attribute("data-theme", "dark")
        expect(tab.locator('meta[name="color-scheme"]')).to_have_attribute("content", "dark")
        tab.locator(".head-theme").click()
        tab.reload(wait_until="load")
        expect(tab.locator("html")).to_have_attribute("data-theme", "light")
        expect(tab.locator('meta[name="theme-color"]')).to_have_attribute("content", "#f8f8fa")
        tab.locator(".head-theme").click()
        expect(tab.locator("html")).to_have_attribute("data-theme", "dark")
    print("Default dark theme and saved light override OK", flush=True)

    # The search form must work from either origin with keyboard or pointer input.
    for site, query, route in [
        ("org", " Alex.Q ", "name/alex"),
        ("com", str(fx["block_with_txs"]), "block/" + str(fx["block_with_txs"])),
        ("org", fx["tip"], "block/" + fx["tip"]),
        ("com", fx["address_miner"], "address/" + fx["address_miner"]),
        ("com", fx["tx_data"], "tx/" + fx["tx_data"]),
    ]:
        visit("/", site, selector="[data-find-block] b:not(:empty)")
        tab.keyboard.press("/")
        assert tab.evaluate("document.activeElement.id === 'findQ'")
        tab.fill("#findQ", "invalid lookup")
        tab.press("#findQ", "Enter")
        assert tab.evaluate("!document.querySelector('#findQ').validity.valid")
        tab.fill("#findQ", query)
        tab.click("[data-find] button")
        tab.wait_for_url(origin("com") + "/explorer/#/" + route)
    visit("/", selector=".pm-chips .pm-flag")
    assert tab.evaluate("document.querySelector('.search-card').offsetHeight === document.querySelector('.pulse-card').offsetHeight")
    link = tab.locator("[data-find-block]")
    assert "#/block/" in link.get_attribute("href")
    link.click()
    tab.wait_for_url("**/explorer/#/block/*")
    print("Explorer search, validation, shortcut and latest block OK", flush=True)

    visit("/talks/#moderation", selector="#registerMode:enabled")
    assert tab.input_value("#talksName") == "zarazi"
    assert tab.is_visible("#founderCode") and tab.is_hidden("#moderation")
    tab.click("#closeAccount")
    tab.click("#talkAccount")
    tab.fill("#talksName", "Zarazi")
    assert tab.is_visible("#founderCode") and tab.is_hidden("#adminLink")
    tab.click("#registerMode")
    assert tab.is_hidden("#founderCode")
    username = "browser_" + secrets.token_hex(4)
    password = secrets.token_urlsafe(32)
    tab.fill("#talksName", username)
    tab.fill("#talksPassword", password)
    tab.click("#authAction")
    tab.wait_for_selector("#composer")
    tab.click("#talkAccount")
    tab.wait_for_selector("#signedIn")
    assert "qbq-dev-talks" not in tab.evaluate("document.cookie")
    tab.click("#createCode")
    tab.wait_for_selector("#linkCode")
    assert len(tab.inner_text("#linkCode")) == 14
    tab.click("#hideCode")
    tab.click("#closeAccount")
    assert tab.locator("#roomHost [data-name]").count() == 0
    assert tab.is_visible("#composer")
    tab.fill("#message", "Plain text <b>only</b>")
    tab.click("#post")
    tab.wait_for_selector(".post-author")
    assert "<b>only</b>" in tab.inner_text("#messages")
    assert not tab.locator("#messages p b").count()
    tab.get_by_role("button", name="Find", exact=True).click()
    tab.fill("#talkSearch", "nothing matches")
    assert tab.is_hidden("#messages .talk-row")
    tab.fill("#talkSearch", "@" + username)
    assert tab.is_visible("#messages .talk-row")
    tab.get_by_role("button", name="Clear", exact=True).click()
    tab.press("#talkSearch", "Escape")
    check_talks_actions(tab, username)
    expect(tab.locator(".talk-members")).to_be_visible()
    expect(tab.locator(".talk-members")).to_contain_text("@" + username)
    assert tab.is_hidden("#moderation")
    tab.click("#talkAccount")
    tab.click("#logout")
    tab.wait_for_selector("#authAction:enabled")
    tab.fill("#talksName", username)
    tab.fill("#talksPassword", password)
    tab.click("#authAction")
    tab.wait_for_selector("#composer")
    tab.click("#talkAccount")
    tab.wait_for_selector("#signedIn")
    tab.click("#logout")
    tab.wait_for_selector("#authAction:enabled")
    assert tab.is_hidden("#linkCode")
    tab.click("#closeAccount")
    expect(tab.locator("#composer")).to_be_hidden()
    expect(tab.locator("#messages .talk-row").first.get_by_text("👍 1", exact=True)).to_be_visible()
    expect(tab.locator("#messages").get_by_role("button", name="Add reaction")).to_have_count(0)
    expect(tab.locator("#messages .talk-mention-self")).to_have_count(0)
    print("Talks registration, pairing, search, literal text, mentions, replies, reactions and sign-out OK", flush=True)

    visit("/q-id/?name=alex.q", selector="[data-card-actions] button")
    photo("site-q-id", "#look-h")
    with tab.expect_download() as download:
        tab.click("[data-card-actions] button:first-child")
    png = download.value.path().read_bytes()
    assert download.value.suggested_filename == "alex.q.png"
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    assert (int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")) == (1200, 700)
    for old in ("/exchange/", "/echange/"):
        visit(old + "#old-reference")
        assert "retired" in tab.locator("h1").inner_text()
        assert "noindex" in tab.locator('meta[name="robots"]').get_attribute("content")
        assert tab.locator('main a[href$="/security/#release-1318"]').count() == 1
        assert tab.locator("main input, main form, main canvas").count() == 0
    visit("/security/#release-1318", site="org")
    assert "Find my returns" in tab.locator("#release-1317").inner_text()
    visit("/developers/", site="org", selector="#runQuery:enabled")
    photo("site-developers")
    tab.select_option("#endpoint", value="/v1/supply")
    tab.click("#runQuery")
    tab.locator("#result").filter(has_text="max_supply").wait_for()
    visit("/network/", selector=".pm-chips .pm-flag")
    photo("site-network")
    tab.click('[data-map-view="2d"]')
    if gallery:
        tab.set_viewport_size({"width": 1440, "height": 1160})
        photo("site-dna-map", "#map-h")
    assert tab.evaluate("document.fonts.check('17px \"QBQ Flags\"', '🇬🇪')")
    tab.click('[data-map-view="table"]')
    tab.wait_for_selector("#dnaTable .pm-flag")
    print("Q-ID export, retired links, recovery guide, API console and map flags OK", flush=True)

    # Exercise real keyboard controls as well as all intermediate slider values.
    guides = {
        "issuance": (29, "Era 29 · 0.00000001 QBQ per block · 20,999,999.727 QBQ issued"),
        "signatures": (10, "10 × 37,078 = 370,780 bytes"),
        "mining": (100, "Wait 100 blocks · Payout at 10,460 · Mature at 10,560"),
        "confirmations": (12, "Tip 8,421 · 12 confirmations for a payment in block 8,410"),
    }
    for width in (390, 1440):
        tab.set_viewport_size({"width": width, "height": 980})
        for slug, (count, expected) in guides.items():
            visit(f"/docs/visual-guides/{slug}/", "org", "light" if width == 390 else "dark", ".guide-control")
            slider = tab.get_by_role("slider")
            assert slider.get_attribute("max") == str(count)
            slider.press("End")
            assert tab.inner_text(".guide-control output") == expected, (slug, width)
            slider.press("Home")
            assert slider.input_value() == "1"
            assert slider.evaluate("""input => {
                const panel = input.closest("[data-viz-steps]"), out = panel.querySelector("output");
                const labels = new Set();
                for (let n = 1; n <= Number(input.max); n++) {
                    input.value = n;
                    input.dispatchEvent(new Event("input"));
                    if (!out.textContent || input.getAttribute("aria-valuetext") !== out.textContent ||
                        panel.scrollWidth > panel.clientWidth || out.scrollWidth > out.clientWidth ||
                        document.body.scrollWidth > innerWidth) return false;
                    labels.add(out.textContent);
                }
                return labels.size === Number(input.max);
            }"""), (slug, width)
    print("Verified 151 slider positions on each of mobile and desktop", flush=True)

    if gallery:
        tab.set_viewport_size({"width": 1440, "height": 1265})
        visit("/", theme="light", selector=".pm-chips .pm-flag")
        photo("site-home-light")
        visit("/", selector=".pm-chips .pm-flag")
        photo("site-home-dark")
        tab.set_viewport_size({"width": 390, "height": 1205})
        photo("site-home-mobile")
        tab.set_viewport_size({"width": 1440, "height": 980})
        photo("site-home-live", ".home-live")
        photo("site-home-emission", "#emission")
        visit("/mining/", theme="light")
        tab.fill("#cHash", "1.5")
        tab.select_option("#cUnit", "kH/s")
        tab.fill("#cPower", "180")
        tab.fill("#cPrice", "0.22")
        photo("site-mining-calculator", "#calculator")
        visit("/docs/", "org", "light")
        photo("site-docs-light")
        visit("/docs/visual-guides/send/", "org", "dark")
        photo("site-docs-illustrated")
        visit("/chrome/", "org")
        photo("site-chrome")
        visit("/news/", theme="light")
        photo("site-news")
        for name, fragment, theme in [
            ("home", "", "dark"),
            ("address-dark", "#/address/" + fx["address_miner"], "dark"),
            ("block", "#/block/" + str(fx["block_with_txs"]), "light"),
            ("transaction", "#/tx/" + fx["tx_data"], "dark"),
            ("distribution", "#/distribution", "light"),
            ("security", "#/security", "dark"),
        ]:
            visit("/explorer/" + fragment, theme=theme)
            photo("explorer-" + name)
    for width in [320, 360, 768, 980, 1170]:
        tab.set_viewport_size({"width": width, "height": 820})
        for site, paths in [
            ("com", ["/", "/exchange/", "/echange/", "/talks/", "/news/", "/q-id/?name=alex.q", "/network/"]),
            ("org", ["/", "/developers/", "/chrome/", "/wallet/", "/docs/wallet-handbook/", "/docs/whitepaper/", "/docs/visual-guides/send/"]),
        ]:
            for path in paths if width in (360, 768) else ["/"]:
                visit(path, site, "light")
                assert tab.evaluate("document.body.scrollWidth <= innerWidth"), (width, site, path)
                if path == "/talks/":
                    assert tab.locator(".talk-room").evaluate("el => el.clientWidth === innerWidth && el.getBoundingClientRect().bottom <= innerHeight + 1")
                if path == "/":
                    assert tab.is_visible(".head-talks")
                    assert tab.locator(".head-talks").evaluate("a => a.href") == origin("com") + "/talks/"
                    assert tab.locator(".site-head-in").evaluate("el => el.scrollWidth <= el.clientWidth")
                    expected = "Built for today. Aiming for 1,000 years." if site == "com" else "Your wallet. Your keys."
                    assert " ".join(tab.inner_text("#hero-h").split()) == expected
                    assert tab.is_visible(".qcoin-art" if site == "com" else ".device-stage")
                    assert tab.locator('.hero a[href$="/docs/whitepaper/"]').first.is_visible()
                    assert tab.evaluate("""() => {
                      const input = document.querySelector('#findQ').getBoundingClientRect();
                      const action = document.querySelector('[data-find] button').getBoundingClientRect();
                      return input.width >= 150 && input.right <= action.left && action.right <= innerWidth;
                    }"""), (width, site, "search layout")
    assert not errors, errors
    context.close()
    print("Mobile layouts OK, no browser errors", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--gallery", type=pathlib.Path)
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    if args.gallery:
        if args.gallery.resolve().is_relative_to((ROOT / "docs/images").resolve()):
            parser.error("This gallery uses test data. Use --gallery .local/preview-gallery and review the captures there.")
        args.gallery.mkdir(parents=True, exist_ok=True)
    if not args.no_build:
        serve.build_preview(out=OUT, ports=PORTS, api=f"http://127.0.0.1:{API}", extra=["--launched"])
    mock = mock_api.QuietServer(("127.0.0.1", API), mock_api.Handler)
    mock.scenario, mock.delay, mock.verbose = "running", 0, False
    threading.Thread(target=mock.serve_forever, daemon=True).start()
    org = serve.start(OUT / "org", PORTS["org"])
    talks = subprocess.Popen(["node", str(ROOT / "deploy/talks/dev.mjs"), str(OUT / "com")], stdout=subprocess.PIPE)
    try:
        if b"Local preview" not in talks.stdout.readline():
            raise RuntimeError("Cannot start the isolated local Talks process.")
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(channel="chrome", headless=True)
            check(browser, args.gallery)
            browser.close()
    finally:
        talks.terminate()
        talks.wait()
        mock.shutdown()
        org.shutdown()


if __name__ == "__main__":
    main()
