"""Check the embedded Bitcoin account on a disposable empty desktop mainnet wallet.

No signing or broadcast. Pass --balance to send a public query for a throwaway
address to Blockstream. Run with the same binary directory and Playwright as studio.py.
"""
import json
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import expect, sync_playwright
from walletctl import ApiError, Wallet, PASSWORD_A, PASSWORD_B


def require_denied(wallet, op, data):
    try:
        wallet.call("/api/bitcoin/account-" + op, data)
    except ApiError:
        return
    raise AssertionError("Expected the Bitcoin request to fail closed")


def check():
    with tempfile.TemporaryDirectory(prefix="qbq-empty-btc-") as folder:
        root = Path(folder)
        if "LOCALAPPDATA" in os.environ:
            os.environ.setdefault("PLAYWRIGHT_BROWSERS_PATH", str(Path(os.environ["LOCALAPPDATA"]) / "ms-playwright"))
        os.environ.update(LOCALAPPDATA=str(root / "local"), APPDATA=str(root / "app"))
        os.environ.pop("QBQ_BITCOIN_MAIN_COOKIE", None)
        for n in [0, 1]:
            profile = root / str(n)
            directory = profile / "mainnet"
            directory.mkdir(parents=True)
            (directory / "settings.json").write_text(json.dumps(dict(
                allow_inbound=False, upnp=False, first_run_done=True, auto_update=False,
                update_check_minutes=0, dna_mode="light", light_nodes=["https://api.qubiqoin.com"]
            )), encoding="utf-8")
            wallet = Wallet(str(profile), network="mainnet", dna_p2p=44822, dna_api=44823)
            try:
                if n:
                    restored = wallet.call("/api/wallets/restore", dict(
                        password=PASSWORD_B, name="Recovery test", phrase=" ".join(words)))
                    result = wallet.call("/api/bitcoin/account-receive", {"wallet": restored["id"]})
                    assert result["address"] == address
                    print("Restored the same Bitcoin address in a second profile.")
                    continue
                new = wallet.call("/api/wallets/create", dict(name="Empty account", password=PASSWORD_A))
                words = new["tokens"]
                active = {"wallet": new["id"]}
                require_denied(wallet, "receive", active)
                quiz = wallet.call("/api/wallets/backup-quiz", {})
                assert wallet.call("/api/wallets/confirm-backup", {
                    "answers": [dict(position=p, token=words[p-1]) for p in quiz["positions"]]
                })["ok"]
                require_denied(wallet, "receive", {"wallet": "wrong"})
                result = wallet.call("/api/bitcoin/account-receive", active)
                address = result["address"]
                assert result["network"] == "bitcoin" and address.startswith("bc1q")
                require_denied(wallet, "review", dict(active, address="bad", rate=1, amount="0.1"))
                require_denied(wallet, "send", dict(active, review="missing", confirmed=True, password=PASSWORD_A))
                with sync_playwright() as pw:
                    browser = pw.chromium.launch()
                    page = browser.new_page(viewport={"width": 1410, "height": 930})
                    errors = []
                    page.on("pageerror", lambda error: errors.append(error))
                    page.goto(wallet.page_url)
                    page.locator('[data-tab="echange"]').click(timeout=30000)
                    for tab in ("swap", "publish", "swaps", "trades", "refunds"):
                        expect(page.locator(f'[data-tab="{tab}"]')).to_have_count(0)
                    exchange = page.locator("#view-echange")
                    expect(exchange).to_contain_text("Trading is disabled on Mainnet")
                    expect(exchange.get_by_text("49-day QBQ lock")).to_be_hidden()
                    exchange.locator("summary").click()
                    expect(exchange.get_by_text("49-day QBQ lock")).to_be_visible()
                    page.locator('[data-tab="bitcoin"]').click(timeout=30000)
                    box = page.locator("#view-bitcoin")
                    expect(box).to_contain_text("Built-in account")
                    expect(box).not_to_contain_text("COOKIE")
                    box.get_by_role("button", name="Add Bitcoin").click()
                    expect(page.locator("#modalBody")).to_contain_text(address, timeout=15000)
                    expect(page.locator("#modalBody .btc-qr")).to_be_visible()
                    page.locator("#modalActs").get_by_role("button", name="Close").click()
                    if "--balance" in sys.argv:
                        result = wallet.call("/api/bitcoin/account-status", active)
                        assert result["sats"] == 0 and result["address"] == address
                        print("Provider confirmed that the disposable account is empty.")
                    box.get_by_role("button", name="Use Bitcoin Core").click()
                    expect(box).to_contain_text("Prepare PSBT")
                    box.get_by_role("button", name="Use built-in Bitcoin").click()
                    expect(box).to_contain_text("Review payment")
                    assert not errors
                    browser.close()
                wallet.call("/api/lock", {})
                require_denied(wallet, "receive", active)
                print("Checked backup, wallet binding, QR, account switching and lock.")
            finally:
                wallet.quit()
                wallet.out.close()


if __name__ == "__main__":
    check()
