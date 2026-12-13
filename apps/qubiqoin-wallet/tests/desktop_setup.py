"""Exercise desktop mainnet setup without a node, wallet keys or external requests.

Use the wallet binary from QUBIQOIN_WALLET_TEST_BIN_DIR or target/release.
The executable runs alone in a temporary directory. The project preset is
inspected only. All connection attempts use a reserved local port.
"""
import json
import os
from pathlib import Path
import shutil
import socket
import tempfile
from unittest.mock import patch

from playwright.sync_api import expect, sync_playwright
import walletctl


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-setup-") as root, socket.socket() as offline:
        binary = Path(walletctl.exe("qubiqoin-wallet"))
        shutil.copy2(binary, Path(root) / binary.name)
        offline.bind(("127.0.0.1", 0))
        local = f"http://127.0.0.1:{offline.getsockname()[1]}"
        data = Path(root) / "data"
        network = data / "mainnet"
        network.mkdir(parents=True)
        # Emulate a picker closed before a choice. The Rust tests also
        # exercise the interactive first launch with an empty directory.
        settings = network / "settings.json"
        settings.write_text(json.dumps(dict(dna_setup_pending=True, auto_update=False,
                                            update_check_minutes=0)), encoding="utf-8")
        with patch.object(walletctl, "BIN", root), patch.dict(os.environ, {"QUBIQOIN_WALLET_DEV_BIN_DIR": root}), sync_playwright() as pw:
            browser = pw.chromium.launch()
            errors = []
            for first_run in (True, False):
                wallet = walletctl.Wallet(str(data), network="mainnet")
                page = browser.new_page(viewport={"width": 1280, "height": 820})
                page.on("pageerror", lambda e: errors.append(str(e)))
                try:
                    page.goto(wallet.page_url)
                    picker = page.locator("#dnaSetup")
                    if first_run:
                        expect(picker).to_be_visible()
                        expect(picker).not_to_contain_text("Devnet")
                        expect(page.locator("#setupFull")).to_have_attribute("aria-pressed", "true")
                        expect(page.locator("#setupInbound")).to_be_checked()
                        expect(page.locator("#setupUpnp")).not_to_be_checked()
                        page.check("#setupUpnp")
                        page.uncheck("#setupInbound")
                        expect(page.locator("#setupUpnp")).to_be_disabled()
                        expect(page.locator("#setupUpnp")).not_to_be_checked()
                        for width in (390, 1280):
                            page.set_viewport_size({"width": width, "height": 820})
                            for mode in ("Full", "Light"):
                                page.click("#setup" + mode)
                                assert picker.evaluate("el => el.scrollWidth <= el.clientWidth + 1"), (width, mode)
                        expect(page.locator("#setupNode")).to_have_value("https://api.qubiqoin.com")
                        page.fill("#setupNode", local)
                        page.click("#setupPreset")
                        expect(page.locator("#setupNode")).to_have_value("https://api.qubiqoin.com")
                        page.fill("#setupNode", "http://node.example.org")
                        with page.expect_response("**/api/dna/mode") as response:
                            page.click("#setupConnect")
                        assert response.value.status == 400
                        expect(picker).to_be_visible()
                        assert wallet.state()["settings"]["dna_setup_pending"]
                        assert not (network / "dna").exists()
                        page.fill("#setupNode", local)
                        page.click("#setupConnect")
                    expect(page.locator("#chooseCreate")).to_be_visible(timeout=12000)
                    expect(page.locator("#onboard")).not_to_contain_text("Devnet")
                    expect(picker).not_to_be_visible()
                    state, _ = wallet.wait("offline light node", lambda s: s["chain"]["stage"] == "failed", 15)
                    assert state["settings"]["dna_mode"] == "light"
                    assert state["settings"]["light_nodes"] == [local]
                    assert not state["settings"]["dna_setup_pending"]
                    assert not state["wallets"] and not (network / "dna").exists()
                    page.locator("#banners").get_by_text("Change connection").click()
                    expect(page.locator("#setupLight")).to_have_attribute("aria-pressed", "true")
                    expect(page.locator("#setupNode")).to_have_value(local)
                    page.click("#setupFull")
                    picker.get_by_text("Cancel", exact=True).click()
                    expect(page.locator("#chooseCreate")).to_be_visible()
                    assert wallet.state()["settings"]["dna_mode"] == "light"
                    assert not errors, errors
                finally:
                    page.close()
                    wallet.quit()
            browser.close()
        assert not (network / "dna").exists()
        print("Desktop setup, saved Light mode and offline recovery passed")


if __name__ == "__main__":
    run()
