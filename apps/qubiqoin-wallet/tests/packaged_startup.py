"""Smoke-test the wallet executable's embedded UI before publishing a package.

Set QUBIQOIN_WALLET_TEST_BIN_DIR to the unpacked payload directory. Requires
Playwright Chromium. No wallet keys, node, miner or external services needed.
"""
import json
import os
from pathlib import Path
import shutil
import tempfile
from unittest.mock import patch

from playwright.sync_api import Error, sync_playwright
import walletctl


def check_ui(browser, wallet):
    page = browser.new_page(service_workers="block")
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc).replace(wallet.token, "[redacted]")))
    page.route("**/*", lambda route: route.continue_()
               if route.request.url.startswith(wallet.origin + "/") else route.abort())
    page.set_default_timeout(10000)
    try:
        page.goto(wallet.page_url)
        if not errors:
            page.locator("#dnaSetup #setupLight").wait_for(state="visible")
            page.locator("#splash").wait_for(state="hidden")
            # Keep checking the dependency graph even if the exchange becomes lazy-loaded.
            page.evaluate("async () => { await import('/ui/market.mjs'); }")
            # Cards and market tools come from website/shared, outside the wallet tree.
            shared = Path(__file__).resolve().parents[3] / "website" / "shared"
            for url, name in (("/assets/qid-card.js", "qid-card.js"),
                              ("/ui/order-tools.js", "order-tools.js"),
                              ("/ui/exchange-chart.js", "exchange-chart.js"),
                              *(("/ui/" + name + ext, name + ext)
                                for name in ("exchange-terminal", "quote-ticket", "quote-chart")
                                for ext in (".js", ".css"))):
                actual = page.evaluate("url => fetch(url).then(r => r.text())", url)
                if actual.replace("\r\n", "\n") != (shared / name).read_text(encoding="utf-8"):
                    raise AssertionError("Stale or missing packaged asset " + name)
    except Error as exc:
        # A navigation failure can include the original URL with its session fragment.
        errors.append(str(exc).replace(wallet.token, "[redacted]"))
    finally:
        page.close()
    if errors:
        raise AssertionError("Packaged wallet startup failed: " + errors[0])


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-packaged-") as root, sync_playwright() as pw:
        binary = Path(walletctl.exe("qubiqoin-wallet"))
        shutil.copy2(binary, Path(root) / binary.name)
        profile = Path(root) / "profile"
        network = profile / "mainnet"
        network.mkdir(parents=True)
        # Stop at the connection picker. Do not launch a node or check for updates.
        settings = dict(dna_setup_pending=True, auto_update=False, update_check_minutes=0)
        (network / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
        browser = pw.chromium.launch()
        try:
            with patch.object(walletctl, "BIN", root), patch.dict(os.environ, {
                "QUBIQOIN_WALLET_DEV_BIN_DIR": root, "NO_PROXY": "127.0.0.1",
            }):
                os.environ.pop("QUBIQOIN_WALLET_DEV_UI_DIR", None)
                wallet = walletctl.Wallet(str(profile), network="mainnet")
                try:
                    check_ui(browser, wallet)
                finally:
                    wallet.quit()
        finally:
            browser.close()
        print("Packaged wallet reached connection setup and loaded the exchange UI.")


if __name__ == "__main__":
    run()
