"""Exercise the preview pages offline in Chrome. Requires Python Playwright, Node with
node:sqlite, Chrome and the release verifier. Run from any directory:
    python website/dev/preview_checks.py
    python website/dev/preview_checks.py --gallery docs/images
Only loopback URLs are allowed. The chat process uses an in-memory test database.
"""
import argparse
import pathlib
import secrets
import subprocess
import threading

from playwright.sync_api import sync_playwright

import mock_api
import serve

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = serve.PREVIEW / "web-checks"
PORTS = {"com": 40921, "org": 48012}
API = 48727


def origin(site):
    return f"http://127.0.0.1:{PORTS[site]}"


def check(browser, gallery):
    fx = mock_api.api_for("running").fixture()
    errors = []
    context = browser.new_context(viewport={"width": 1440, "height": 980}, locale="en-US")
    context.route("**/*", lambda r: r.continue_() if r.request.url.startswith("http://127.0.0.1:") else r.abort())
    tab = context.new_page()
    tab.set_default_timeout(8000)
    tab.on("pageerror", lambda error: errors.append(str(error)))
    tab.on("console", lambda msg: errors.append(msg.text) if msg.type == "error" else None)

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

    visit("/talks/", selector="#registerMode:enabled")
    tab.click("#registerMode")
    photo("site-talks")
    username = "browser_" + secrets.token_hex(4)
    password = secrets.token_urlsafe(32)
    tab.fill("#talksName", username)
    tab.fill("#talksPassword", password)
    tab.click("#authAction")
    tab.wait_for_selector("#signedIn")
    assert "qbq-dev-talks" not in tab.evaluate("document.cookie")
    tab.click("#createCode")
    tab.wait_for_selector("#linkCode")
    assert len(tab.inner_text("#linkCode")) == 14
    tab.click("#hideCode")
    tab.fill("#message", "Plain text <b>only</b>")
    tab.click("#post")
    tab.wait_for_selector(".post-author")
    assert "<b>only</b>" in tab.inner_text("#messages")
    assert not tab.locator("#messages p b").count()
    tab.click("#logout")
    tab.wait_for_selector("#authAction:enabled")
    tab.fill("#talksName", username)
    tab.fill("#talksPassword", password)
    tab.click("#authAction")
    tab.wait_for_selector("#signedIn")
    tab.click("#logout")
    tab.wait_for_selector("#authAction:enabled")
    assert tab.is_hidden("#linkCode")
    print("Talks registration, session, pairing, literal text and sign-out OK", flush=True)

    visit("/q-id/?name=alex.q", selector="[data-card-actions] button")
    photo("site-q-id", "#look-h")
    with tab.expect_download() as download:
        tab.click("[data-card-actions] button:first-child")
    png = download.value.path().read_bytes()
    assert download.value.suggested_filename == "alex.q.png"
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    assert (int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")) == (1200, 700)
    visit("/echange/")
    photo("site-echange")
    tab.fill("#listedAt", "2026-12-13T12:00")
    assert tab.get_attribute('[data-duration="1176"]', "datetime") == "2027-01-31T12:00:00.000Z"
    assert tab.get_attribute('[data-duration="1200"]', "datetime") == "2027-02-01T12:00:00.000Z"
    visit("/developers/", site="org", selector="#runQuery:enabled")
    photo("site-developers")
    tab.select_option("#endpoint", value="/v1/supply")
    tab.click("#runQuery")
    tab.locator("#result").filter(has_text="max_supply").wait_for()
    visit("/network/", selector=".pm-chips .pm-flag")
    photo("site-network")
    tab.click('[data-map-view="2d"]')
    photo("site-dna-map", "[data-map-views]")
    assert tab.evaluate("document.fonts.check('17px \"QBQ Flags\"', '🇬🇪')")
    tab.click('[data-map-view="table"]')
    tab.wait_for_selector("#dnaTable .pm-flag")
    print("Q-ID export, contracts timeline, API console and map flags OK", flush=True)

    if gallery:
        visit("/", theme="light", selector=".pm-chips .pm-flag")
        photo("site-home-light")
        visit("/", selector=".pm-chips .pm-flag")
        photo("site-home-dark")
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
    for width in [360, 768]:
        tab.set_viewport_size({"width": width, "height": 820})
        for site, paths in [
            ("com", ["/", "/echange/", "/talks/", "/news/", "/q-id/?name=alex.q", "/network/"]),
            ("org", ["/", "/developers/", "/chrome/", "/docs/wallet-handbook/"]),
        ]:
            for path in paths:
                visit(path, site, "light")
                assert tab.evaluate("document.body.scrollWidth <= innerWidth"), (width, site, path)
    assert not errors, errors
    context.close()
    print("Mobile layouts OK, no browser errors", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--gallery", type=pathlib.Path)
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    if args.gallery:
        args.gallery.mkdir(parents=True, exist_ok=True)
    if not args.no_build:
        serve.build_preview(out=OUT, ports=PORTS, api=f"http://127.0.0.1:{API}", extra=["--launched"])
    mock = mock_api.QuietServer(("127.0.0.1", API), mock_api.Handler)
    mock.scenario, mock.market, mock.delay, mock.verbose = "running", None, 0, False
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
