"""Capture the packaged wallet using an isolated test fixture and no miner.

Set QUBIQOIN_WALLET_TEST_BIN_DIR to the release payload, QBQ_STUDIO_DATA
to the parent of the Devnet e2e fixture, then run this script from the repo
root. A new empty test profile provides setup and Bitcoin screenshots.
"""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import tempfile
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

import walletctl
from walletctl import PASSWORD_A, PASSWORD_B, Wallet


OUT = Path(os.environ.get("QBQ_GALLERY_OUT", Path(walletctl.ROOT) / "docs/images"))
VERSION = os.environ.get("QBQ_GALLERY_VERSION")
SOURCE = Path(os.environ.get("QBQ_STUDIO_DATA", Path(walletctl.WORK) / "e2e"))


@contextmanager
def session(browser, profile, network, *, signup=False):
    storage = profile / network
    storage.mkdir(parents=True, exist_ok=True)
    prefs = storage / "settings.json"
    settings = json.loads(prefs.read_text(encoding="utf8")) if prefs.exists() else {}
    settings.update(allow_inbound=False, upnp=False, manual_peers=[], auto_update=False,
                    update_check_minutes=0, first_run_done=True, dna_setup_pending=signup)
    if network == "mainnet" and not signup:
        settings.update(dna_mode="light", light_nodes=["https://api.qubiqoin.com"])
    prefs.write_text(json.dumps(settings), encoding="utf8")
    w = Wallet(str(profile), network=network, dna_api=44243, dna_p2p=44242)
    width, height = (1280, 860) if profile.name == "setup" else (1500, 1080) if network == "mainnet" else (1512, 1010)
    page = browser.new_page(viewport={"width": width, "height": height}, service_workers="block")
    page.set_default_timeout(15000)
    errors = []

    def guard(route):
        path = urlsplit(route.request.url).path
        if path == "/api/mining/devices":
            # The gallery must never launch a miner, including for hardware discovery.
            return route.fulfill(json=dict(gpus=[], cpu_threads=os.cpu_count() or 1, suggested=dict(
                backend="cpu", why="CPU example. Device discovery is off for this demonstration.")))
        if path.startswith(("/api/market", "/api/echange", "/api/mining/start", "/api/miner/start",
                            "/api/send/execute", "/api/bitcoin/account-send", "/api/bitcoin/account-poll")):
            errors.append("Unexpected request " + path)
            return route.abort()
        route.continue_()

    page.route("**/api/**", guard)
    page.on("pageerror", lambda err: errors.append(str(err).replace(w.token, "[session]")[:180]))
    try:
        if VERSION:
            assert w.state()["app"]["version"] == VERSION
        yield w, page
        assert w.state()["miner"]["phase"] == "stopped"
        assert not errors, errors
    except Exception as exc:
        raise AssertionError(str(exc).replace(w.token, "[session]")[:800] + str(errors)) from None
    finally:
        page.close()
        w.quit()
        w.out.close()


def shot(page, name):
    if os.environ.get("QBQ_GALLERY_SHOT", name) != name:
        return
    page.mouse.move(0, 0)
    page.evaluate("document.fonts.ready")
    page.wait_for_timeout(420)
    if VERSION:
        expect(page.locator("#walletVersion")).to_have_text(VERSION)
    expect(page.locator("#backup")).to_be_hidden()
    assert page.locator("#page").evaluate("p=>p.scrollWidth<=p.clientWidth+1")
    page.screenshot(path=OUT / ("wallet-" + name + ".png"), animations="disabled")
    print("Captured", name, flush=True)


def tab(page, name):
    page.locator(f'[data-tab="{name}"]').click()
    expect(page.locator("#view-" + name)).to_be_visible()
    page.wait_for_timeout(250)


def setup(browser, temp):
    with session(browser, temp / "setup", "mainnet", signup=True) as (w, page):
        page.goto(w.page_url)
        expect(page.locator("#dnaSetup")).to_be_visible()
        shot(page, "first-dna")
        page.click("#setupLight")
        shot(page, "first-dna-light")
        assert not w.state()["wallets"]
    with session(browser, temp / "setup", "devnet") as (w, page):
        page.goto(w.page_url)
        expect(page.locator("#chooseCreate")).to_be_visible()
        shot(page, "welcome")
        page.click("#chooseCreate")
        shot(page, "create")
        page.locator("#onboard").get_by_role("button", name="Back").click()
        page.click("#chooseRestore")
        shot(page, "restore")
        assert not w.state()["wallets"]


def accounts(browser, temp):
    with session(browser, temp / "empty", "mainnet") as (w, page):
        # Never use a previous profile here. No Bitcoin balance query is needed.
        assert not w.state()["wallets"]
        account = w.call("/api/wallets/create", dict(name="Example only · Do not send funds", password=PASSWORD_A))
        quiz = w.call("/api/wallets/backup-quiz", {})
        assert w.call("/api/wallets/confirm-backup", {
            "answers": [dict(position=p, token=account["tokens"][p-1]) for p in quiz["positions"]]
        })["ok"]
        active = {"wallet": account["id"]}
        del account
        assert w.call("/api/recovery", dict(active, op="status"))["jobs"] == []
        for path in ["/api/market/locked/submit", "/api/market/funding", "/api/market/review",
                     "/api/echange/keys", "/api/recovery", "/api/recovery/vault"]:
            for op in ("review", "sign", "publish", "reserve", "lock", "fund"):
                try:
                    w.call(path, dict(active, op=op))
                except walletctl.ApiError as err:
                    assert err.status in (400, 404, 405)
                else:
                    raise AssertionError("Unexpected successful operation at " + path)
        w.wait("Mainnet light sync", lambda s: s["chain"]["stage"] == "ready"
               and s["chain"]["height"] == s["wallet"]["height"] and not s["sync_error"], 240)
        page.goto(w.page_url)
        expect(page.locator("#app")).to_be_visible()
        for name in ("echange", "swap", "publish", "trades", "swaps", "refunds"):
            expect(page.locator(f'[data-tab="{name}"]')).to_have_count(0)
        tab(page, "recovery")
        expect(page.locator("#view-recovery")).to_contain_text("No returns tracked")
        expect(page.get_by_role("button", name="Find my returns")).to_be_visible()
        shot(page, "recovery")
        tab(page, "bitcoin")
        expect(page.locator("#view-bitcoin")).to_contain_text("Balance not checked")
        shot(page, "bitcoin")
        page.get_by_role("button", name="Add Bitcoin").click()
        expect(page.locator("#modalBody .btc-qr svg")).to_be_visible()
        expect(page.locator("#modalBody")).to_contain_text("Example only · Do not send funds")
        shot(page, "bitcoin-qr")
        assert not w.state()["wallet"]["bitcoin_live"]


def desktop(browser, temp):
    profile = temp / "fixture"
    shutil.copytree(SOURCE / "devnet", profile / "devnet", ignore=shutil.ignore_patterns(
        "wallet-instance.url", "update-state", "update-state.lock", "wallet.log"))
    with session(browser, profile, "devnet") as (w, page):
        w.wait("test chain", lambda s: s["chain"]["stage"] == "ready" and (s["chain"]["height"] or 0) > 1, 90)
        first, second = [next(v for v in w.state()["wallets"] if v["name"] == name)
                         for name in ("Main wallet", "Second wallet")]
        if not first["active"]:
            w.call("/api/wallets/use", {"id": first["id"]})
        page.goto(w.page_url)

        def unlock(pw):
            page.locator("#unlockPw").fill(pw)
            page.click("#unlockBtn")
            expect(page.locator("#app")).to_be_visible(timeout=60000)
            page.wait_for_timeout(800)

        unlock(PASSWORD_A)
        tab(page, "overview")
        expect(page.locator('[data-tab="recovery"]')).to_have_count(0)
        page.click("#cmdBtn")
        expect(page.locator("#cmdkInput")).to_be_visible()
        shot(page, "command")
        page.keyboard.press("Escape")
        for name in ("receive", "history", "qpay", "qverify", "split", "vault", "escrow",
                     "developers", "console", "dna", "mining", "security", "settings", "send"):
            tab(page, name)
            if name == "qpay":
                page.fill("#qpayAmount", "2.50")
                page.fill("#qpayLabel", "Studio · Invoice 021")
                page.click("#qpayCreate")
                expect(page.locator("#qpayQr svg")).to_be_visible()
            if name == "console":
                for cmd in ("getblockcount", "getbalance", "getverification"):
                    page.fill("#terminal", cmd)
                    page.press("#terminal", "Enter")
                    page.wait_for_timeout(250)
                expect(page.locator(".term-out")).to_contain_text("getverification")
            if name == "send":
                paid = next(r["recipients"][0] for r in w.state()["wallet"]["history"]
                            if r["kind"] == "sent" and r["recipients"])
                page.fill("#sendTo", paid)
                page.fill("#sendAmt", "1.25")
                expect(page.locator("#resolvedAddr")).to_be_visible()
            if name in ("dna", "mining"):
                page.wait_for_timeout(1800)
            shot(page, name)
        page.click("#reviewBtn")
        expect(page.locator("#signBtn")).to_be_visible()
        shot(page, "send-review")
        page.locator("#modal").get_by_role("button", name="Discard", exact=True).click()
        w.call("/api/wallets/use", {"id": second["id"]})
        unlock(PASSWORD_B)
        tab(page, "overview")
        page.locator("#rail").evaluate("r => r.scrollTop=0")
        shot(page, "overview")
        page.locator("[data-qbq-theme-toggle]").click()
        shot(page, "overview-light")
        page.locator("[data-qbq-theme-toggle]").click()
        tab(page, "qid")
        shot(page, "q-id")
        card = page.locator("#qidMine").get_by_role("button", name="Q-ID card")
        if card.count():
            card.first.click()
        else:
            tab(page, "receive")
            page.get_by_role("button", name="Share address card").click()
        expect(page.locator(".identity-card")).to_be_visible()
        shot(page, "card")


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-public-gallery-") as work, sync_playwright() as pw:
        temp = Path(work)
        binary = temp / "bin"
        binary.mkdir()
        for name in ("qubiqoind.exe", "qubiqoin-wallet.exe"):
            shutil.copyfile(Path(walletctl.BIN) / name, binary / name)
        walletctl.BIN = str(binary)
        OUT.mkdir(parents=True, exist_ok=True)
        browser = pw.chromium.launch()
        try:
            for step in (setup, desktop, accounts):
                if os.environ.get("QBQ_GALLERY_ONLY", step.__name__) == step.__name__:
                    step(browser, temp)
        finally:
            browser.close()


if __name__ == "__main__":
    run()
