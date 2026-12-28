"""Release gallery and UI checks with a disposable copy of the private devnet test wallets.

Use after e2e_devnet.py. Requires playwright and its Chromium browser. No private
profile, production wallet, or mainnet credentials are used by this test.
"""
from pathlib import Path
import shutil
import os
import sys
import tempfile
from playwright.sync_api import sync_playwright, expect
from walletctl import Wallet, WORK, ROOT, PASSWORD_A, PASSWORD_B


def run():
    out = Path(ROOT) / "docs" / "images"
    with tempfile.TemporaryDirectory(prefix="qbq-studio-") as temp, sync_playwright() as pw:
        data = Path(temp) / "dev"
        source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e"))
        shutil.copytree(source / "devnet", data / "devnet")
        w = Wallet(str(data), dna_api=42861, dna_p2p=42860, dev="--dev" in sys.argv)
        browser = pw.chromium.launch()
        try:
            page = browser.new_page(viewport={"width": 1500, "height": 1080}, accept_downloads=True)
            # This isolated browser test uses no Bitcoin Core or miner process.
            page.route("**/api/bitcoin/status", lambda route: route.fulfill(
                json=dict(network="regtest", sats=0, pending=0)))
            page.route("**/api/mining/devices", lambda route: route.fulfill(json=dict(
                gpus=[], cpu_threads=os.cpu_count() or 1, suggested=dict(
                    backend="cpu", why="CPU example. Device discovery is off for this demonstration."))))
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("console", lambda e: errors.append(e.text) if e.type == "error" else None)
            w.wait("ready", lambda s: s["chain"]["stage"] == "ready", 60)
            first, second = [next(x for x in w.state()["wallets"] if x["name"] == n) for n in ("Main wallet", "Second wallet")]
            if not first["active"]:
                w.call("/api/wallets/use", {"id": first["id"]})
            page.goto(w.page_url)
            page.locator("#unlockPw").fill(PASSWORD_A)
            page.locator("#unlockBtn").click()
            expect(page.locator("#app")).to_be_visible(timeout=60000)
            page.wait_for_timeout(900)
            if page.locator("html").get_attribute("data-theme") != "dark":
                page.locator("[data-qbq-theme-toggle]").click()

            def tab(name):
                page.locator('[data-tab="' + name + '"]').click()
                expect(page.locator("#view-"+name)).to_be_visible()
                page.wait_for_timeout(650)

            def shot(name):
                page.wait_for_timeout(400)
                page.screenshot(path=out / ("wallet-" + name + ".png"))
                print("Captured", name, flush=True)

            tab("overview")
            shot("overview")
            for flow in ("in", "out", "all"):
                choice = page.locator(f'.ov-filters [data-flow="{flow}"]')
                choice.click()
                expect(choice).to_have_attribute("aria-pressed", "true")
                expect(page.locator('.ov-filters [aria-pressed="true"]')).to_have_count(1)
            expect(page.locator("#ovNet")).to_be_hidden()
            page.locator(".ov-network summary").click()
            expect(page.locator("#ovNet")).to_be_visible()
            page.locator(".ov-network summary").click()
            menu = page.locator('[data-section="Wallet"] .rail-group')
            menu.click()
            expect(page.locator('[data-tab="bitcoin"]')).to_be_hidden()
            menu.click()
            expect(page.locator('[data-tab="bitcoin"]')).to_be_visible()
            for label, anchor in [
                ("My addresses", "recvList"), ("Recovery backup", "revealBtn"),
                ("Automatic lock", "lockSel"), ("Theme & sounds", "soundSwitch"), ("Updates", "autoUpdNote"),
            ]:
                page.click("#cmdBtn")
                page.fill("#cmdkInput", label)
                page.locator("#cmdkList .cmdk-it b").get_by_text(label, exact=True).click()
                assert page.locator("#" + anchor).evaluate('el => el.closest(".card") === document.activeElement')
                expect(page.locator("#modal")).to_be_hidden()
            expect(page.locator("[data-tab=talks], #view-talks, [data-tab=news], #view-news")).to_have_count(0)
            with page.expect_response(lambda r: r.url == w.origin + "/api/open") as opened:
                page.click('[data-external="news"]')
            result = opened.value.json()
            assert result["url"] == "https://qubiqoin.com/news/" and not result["opened"]
            expect(page.locator("#view-settings")).to_be_visible()
            for name in ["bitcoin","map","developers","chrome","console"]:
                tab(name)
                assert page.locator("#page").evaluate("x=>x.scrollWidth<=x.clientWidth+1"), name
            for cmd in ["getblockcount","getbalance","getblockchaininfo"]:
                page.locator("#terminal").fill(cmd)
                page.locator("#terminal").press("Enter")
            expect(page.locator(".term-out")).to_contain_text("verification")
            shot("console")
            page.locator("#terminal").fill("unrecognized not-a-password")
            page.locator("#terminal").press("Enter")
            expect(page.locator(".term-out")).not_to_contain_text("not-a-password")
            tab("settings")
            page.locator("#soundSwitch").uncheck()
            page.wait_for_timeout(600)
            assert not w.state()["settings"]["sounds"]
            page.locator("#soundSwitch").check()
            page.wait_for_timeout(600)
            assert w.state()["settings"]["sounds"]
            shot("settings")
            tab("dna")
            page.wait_for_timeout(2000)
            shot("dna")
            tab("mining")
            page.wait_for_timeout(3500)
            shot("mining")
            tab("receive")
            page.get_by_role("button", name="Share address card").click()
            expect(page.locator(".identity-card")).to_be_visible()
            with page.expect_download() as download:
                page.get_by_role("button", name="Save PNG").click()
            assert Path(download.value.path()).read_bytes()[:8] == bytes.fromhex("89504e470d0a1a0a")
            shot("card")
            page.locator("#modalClose").click()
            tab("send")
            paid = next(r["recipients"][0] for r in w.state()["wallet"]["history"] if r["kind"] == "sent" and r["recipients"])
            page.locator("#sendTo").fill(paid)
            page.locator("#sendAmt").fill("1.25")
            page.wait_for_timeout(600)
            expect(page.locator("#resolvedAddr")).to_be_visible()
            page.locator("#reviewBtn").click()
            expect(page.locator("#signBtn")).to_be_visible(timeout=15000)
            shot("send-review")
            page.locator("#modal").get_by_role("button",name="Discard",exact=True).click()
            expect(page.locator("#modal")).to_be_hidden()
            # Stop the first page's payment event polling before switching sessions out of band.
            page.goto("about:blank")
            w.call("/api/wallets/use", {"id":second["id"]})
            page.goto(w.page_url)
            page.locator("#unlockPw").fill(PASSWORD_B)
            page.locator("#unlockBtn").click()
            expect(page.locator("#app")).to_be_visible(timeout=60000)
            tab("qid")
            shot("q-id")
            if page.locator("#qidMine").get_by_role("button", name="Q-ID card").count():
                page.locator("#qidMine").get_by_role("button", name="Q-ID card").first.click()
                expect(page.locator(".identity-card")).to_be_visible()
                shot("card")
                page.locator("#modalClose").click()
            page.set_viewport_size({"width":430,"height":860})
            for name in ["overview","console","bitcoin","map","developers"]:
                tab(name)
                if not page.locator("#page").evaluate("x=>x.scrollWidth<=x.clientWidth+1"):
                    errors.append("narrow overflow in "+name)
            assert not errors, errors
            print("All wallet UI checks passed.")
        finally:
            browser.close()
            w.quit()


if __name__ == "__main__":
    run()
