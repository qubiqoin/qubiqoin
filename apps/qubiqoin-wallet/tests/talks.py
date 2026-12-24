"""Regression test for upgrading from versions with an embedded community room.

Use the disposable Devnet from studio.py. Even with a remembered Talks
tab, the desktop opens Overview and never requests chat content. News only
resolves an allowlisted browser URL from an explicit user gesture.
"""
import os
from pathlib import Path
import shutil
import tempfile
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright
from walletctl import PASSWORD_A, WORK, Wallet


def check(page, wallet):
    requests = []
    page.on("request", lambda req: requests.append(urlsplit(req.url).path))
    first = next(w for w in wallet.state()["wallets"] if w["name"] == "Main wallet")
    if not first["active"]:
        wallet.call("/api/wallets/use", {"id": first["id"]})
    page.add_init_script("sessionStorage.setItem('qbq-tab', 'talks')")
    page.goto(wallet.page_url)
    page.fill("#unlockPw", PASSWORD_A)
    page.click("#unlockBtn")
    expect(page.locator("#app")).to_be_visible(timeout=60000)
    expect(page.locator("#view-overview")).to_be_visible()
    expect(page.locator("#view-talks, [data-tab=talks], #view-news, [data-tab=news]")).to_have_count(0)
    page.click("#cmdBtn")
    page.fill("#cmdkInput", "Talks")
    expect(page.locator("#cmdkList .cmdk-it")).to_have_count(0)
    page.fill("#cmdkInput", "News")
    action = page.locator("#cmdkList .cmdk-it").filter(has_text="News")
    expect(action).to_have_count(1)
    assert "/api/open" not in requests
    with page.expect_response(lambda r: r.url == wallet.origin + "/api/open") as response:
        action.click()
    result = response.value.json()
    assert result["url"] == "https://qubiqoin.com/news/" and not result["opened"]
    expect(page.locator("#view-overview")).to_be_visible()
    assert not any("talks" in r for r in requests)
    assert requests.count("/api/open") == 1
    print("Legacy startup, community isolation and external News shortcut verified.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="qbq-talks-ui-") as tmp, sync_playwright() as pw:
        source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e"))
        profile = Path(tmp) / "dev"
        shutil.copytree(source / "devnet", profile / "devnet")
        desktop = Wallet(str(profile), dna_api=42935, dna_p2p=42934)
        browser = pw.chromium.launch()
        try:
            desktop.wait("ready", lambda s: s["chain"]["stage"] == "ready", 70)
            check(browser.new_page(viewport={"width": 1500, "height": 1050}, timezone_id="UTC"), desktop)
        finally:
            browser.close()
            desktop.quit()
            desktop.out.close()
