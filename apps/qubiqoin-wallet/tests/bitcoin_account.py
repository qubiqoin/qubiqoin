"""Check the embedded Bitcoin account on a disposable empty desktop mainnet wallet.

No signing or broadcast. Pass --balance to send a public query for a throwaway
address to Blockstream. Set QBQ_ZXING_JAR to the Android project's ZXing
core jar for independent decode checks. Live balance responses are mocked.
--screenshots FOLDER syncs a new empty wallet with the public QBQ Mainnet
Light node before capture, without Bitcoin balance queries. The receiving
address is illustrative only. Never send Bitcoin to the example QR code.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from playwright.sync_api import expect, sync_playwright
from walletctl import ApiError, Wallet, PASSWORD_A, PASSWORD_B


def require_denied(wallet, op, data):
    try:
        wallet.call("/api/bitcoin/account-" + op, data)
    except ApiError:
        return
    raise AssertionError("Expected the Bitcoin request to fail closed")


def verify_qr(page, folder, address, width):
    page.set_viewport_size({"width": width, "height": 930})
    qr = page.locator("#modalBody .btc-qr svg")
    expect(qr).to_be_visible()
    dimensions = qr.bounding_box()
    assert dimensions["width"] >= 180 and abs(dimensions["width"] - dimensions["height"]) <= 1
    assert page.locator("#modalBody").evaluate("el => el.scrollWidth <= el.clientWidth + 1")
    assert qr.get_attribute("viewBox").startswith("-4 -4 ")
    jar = os.environ.get("QBQ_ZXING_JAR")
    if not jar:
        return
    screenshot = folder / "qr.png"
    qr.screenshot(path=str(screenshot))
    source = folder / "ReadQr.java"
    source.write_text("""
        import java.io.File;
        import javax.imageio.ImageIO;
        import com.google.zxing.*;
        import com.google.zxing.common.HybridBinarizer;
        import com.google.zxing.qrcode.QRCodeReader;
        class ReadQr {
          public static void main(String[] args) throws Exception {
            var im = ImageIO.read(new File(args[0]));
            int w = im.getWidth(), h = im.getHeight();
            var pixels = new RGBLuminanceSource(w,h,im.getRGB(0,0,w,h,null,0,w));
            var bitmap = new BinaryBitmap(new HybridBinarizer(pixels));
            System.out.print(new QRCodeReader().decode(bitmap).getText());
          }
        }
    """, encoding="utf-8")
    decoded = subprocess.check_output(["java", "-Djava.awt.headless=true", "-cp", jar, str(source),
                                       str(screenshot)], text=True, timeout=30)
    assert decoded == "bitcoin:" + address
    print(f"Decoded the rendered Bitcoin payment QR at {width}px.", flush=True)


def check(screenshots=None, balance=False):
    with tempfile.TemporaryDirectory(prefix="qbq-empty-btc-") as folder:
        root = Path(folder)
        if "LOCALAPPDATA" in os.environ:
            os.environ.setdefault("PLAYWRIGHT_BROWSERS_PATH", str(Path(os.environ["LOCALAPPDATA"]) / "ms-playwright"))
        os.environ.update(LOCALAPPDATA=str(root / "local"), APPDATA=str(root / "app"))
        os.environ["QBQ_BITCOIN_MAIN_COOKIE"] = str(root / "unused-test-cookie")
        for n in [0, 1]:
            profile = root / str(n)
            directory = profile / "mainnet"
            directory.mkdir(parents=True)
            (directory / "settings.json").write_text(json.dumps(dict(
                allow_inbound=False, upnp=False, first_run_done=True, auto_update=False,
                update_check_minutes=0, dna_mode="light",
                light_nodes=["https://api.qubiqoin.com" if screenshots else "http://127.0.0.1:44826"]
            )), encoding="utf-8")
            wallet = Wallet(str(profile), network="mainnet", dna_p2p=44822, dna_api=44823)
            try:
                if n:
                    restored = wallet.call("/api/wallets/restore", dict(
                        password=PASSWORD_B, name="Recovery test", phrase=" ".join(words)))
                    result = wallet.call("/api/bitcoin/account-receive", {"wallet": restored["id"]})
                    assert result["address"] == address
                    assert wallet.state()["wallet"]["bitcoin_live"] is False
                    print("Restored the same Bitcoin address in a second profile.")
                    continue
                name = "Example only · Do not send funds" if screenshots else "Empty account"
                new = wallet.call("/api/wallets/create", dict(name=name, password=PASSWORD_A))
                words = new["tokens"]
                active = {"wallet": new["id"]}
                require_denied(wallet, "receive", active)
                require_denied(wallet, "live", dict(active, enabled=True))
                quiz = wallet.call("/api/wallets/backup-quiz", {})
                assert wallet.call("/api/wallets/confirm-backup", {
                    "answers": [dict(position=p, token=words[p-1]) for p in quiz["positions"]]
                })["ok"]
                require_denied(wallet, "receive", {"wallet": "wrong"})
                require_denied(wallet, "live", {"wallet": "wrong", "enabled": True})
                require_denied(wallet, "live", dict(active, enabled="true"))
                require_denied(wallet, "poll", active)
                result = wallet.call("/api/bitcoin/account-receive", active)
                address = result["address"]
                assert result["network"] == "bitcoin" and address.startswith("bc1q")
                require_denied(wallet, "review", dict(active, address="bad", rate=1, amount="0.1"))
                require_denied(wallet, "send", dict(active, review="missing", confirmed=True, password=PASSWORD_A))
                if screenshots:
                    wallet.wait("Mainnet Light sync", lambda s: s["chain"]["stage"] == "ready"
                                and s["chain"]["height"] == s["wallet"]["height"] and not s["sync_error"], 240)
                with sync_playwright() as pw:
                    browser = pw.chromium.launch()
                    page = browser.new_page(viewport={"width": 1500, "height": 1080})
                    errors = []
                    checks = []
                    core_checks = []
                    if not screenshots:
                        page.clock.install()

                    def capture(name):
                        if screenshots:
                            screenshots.mkdir(parents=True, exist_ok=True)
                            page.mouse.move(1, 1)
                            page.wait_for_timeout(500)
                            assert not checks and not core_checks and not errors
                            assert not wallet.state()["wallet"]["bitcoin_live"]
                            page.screenshot(path=str(screenshots / name), animations="disabled")

                    def report(route):
                        assert route.request.post_data_json == active
                        checks.append(route.request.url)
                        count = len(checks)
                        if count == 3:
                            route.fulfill(status=400, json={"error": "Provider unavailable"})
                            return
                        route.fulfill(json=dict(network="bitcoin", address=address,
                                                sats=0 if count == 1 else 123456,
                                                pending=123456 if count == 1 else 0))

                    def core_report(route):
                        core_checks.append(route.request.url)
                        route.fulfill(json=dict(network="bitcoin", sats=2000000, pending=1))

                    page.route("**/api/bitcoin/account-poll", report)
                    page.route("**/api/bitcoin/account-status", report)
                    page.route("**/api/bitcoin/status", core_report)
                    # Keep the private test account and its archived activity off the public relay.
                    page.route("**/api/market/locked*", lambda route: route.fulfill(json=dict(
                        version=2, network="mainnet", pair="QBQ/BTC", mode="locked_quotes",
                        settlement=False, time=int(time.time()), btc_ready=True, qbq_ready=True,
                        quotes=[], deposits=[], owned=[])))
                    page.route("**/api/market/feed", lambda route: route.fulfill(json=dict(
                        version=1, network="mainnet", pair="QBQ/BTC", mode="cancel_only",
                        settlement=False, price=None, time=int(time.time()), orders=[], trades=[],
                        requests=[], history=[], legacy_requests=[], activity=[])))
                    page.on("pageerror", lambda error: errors.append(error))
                    page.goto(wallet.page_url)
                    page.locator('[data-tab="echange"]').click(timeout=30000)
                    for tab in ("quickswap", "swap", "publish", "swaps", "trades", "refunds"):
                        expect(page.locator(f'[data-tab="{tab}"]')).to_have_count(0)
                    exchange = page.locator("#view-echange")
                    expect(exchange.locator("#market-archive")).to_contain_text("Request archive")
                    expect(exchange).to_contain_text("Cancellations only")
                    expect(exchange).to_contain_text("No requests for this wallet", timeout=25000)
                    expect(exchange.locator(".archive-layout")).not_to_contain_text("Quick Swap")
                    expect(exchange.locator(".xt-ticket")).to_contain_text("Find quotes")
                    expect(exchange.locator(".xt-ticket")).not_to_contain_text("Review lock")
                    expect(exchange.locator(".xt-chart")).to_be_visible()
                    expect(exchange.get_by_text("49-day QBQ lock")).to_be_hidden()
                    expect(exchange).to_contain_text("Balance not checked")
                    capture("btc-exchange.png")
                    exchange.get_by_role("button", name="Add Bitcoin").click()
                    modal = page.locator("#modalBody")
                    expect(modal).to_contain_text(address)
                    expect(modal.locator(".btc-qr svg")).to_be_visible()
                    expect(modal.get_by_role("button", name="Enable live balance")).to_be_visible()
                    page.locator("#modalActs").get_by_role("button", name="Close").click()
                    assert not checks
                    exchange.get_by_role("button", name="Send Bitcoin").click()
                    box = page.locator("#view-bitcoin")
                    expect(box).to_contain_text("Built-in account")
                    expect(box).not_to_contain_text("COOKIE")
                    expect(box).to_contain_text("Balance not checked")
                    if screenshots:
                        capture("btc-wallet.png")
                        box.get_by_role("button", name="Add Bitcoin").click()
                        expect(modal).to_contain_text(address)
                        expect(modal).to_contain_text("Example only · Do not send funds")
                        expect(modal.locator(".btc-qr svg")).to_be_visible()
                        capture("btc-deposit.png")
                        browser.close()
                        print("Captured empty wallet and deposit screens without Bitcoin balance queries.")
                        print("For the caption: Example only. Never send Bitcoin to this QR code or address.")
                        return
                    box.get_by_placeholder("Bitcoin address").fill("draft destination")
                    box.get_by_placeholder("0.00000000").fill("0.025")
                    box.get_by_role("button", name="Add Bitcoin").click()
                    expect(page.locator("#modalBody")).to_contain_text(address, timeout=15000)
                    expect(page.locator("#modalBody .btc-qr")).to_be_visible()
                    for width in (1410, 390):
                        verify_qr(page, root, address, width)
                    page.set_viewport_size({"width": 1410, "height": 930})
                    assert not checks, "Displaying the deposit QR disclosed the Bitcoin address"
                    modal.get_by_role("button", name="Enable live balance").click()
                    expect(modal.locator(".btc-totals")).to_contain_text("0.00123456 BTC")
                    assert len(checks) == 1 and checks[0].endswith("/account-poll")
                    assert wallet.state()["wallet"]["bitcoin_live"] is True
                    assert active["wallet"] in json.loads((directory / "settings.json").read_text())["bitcoin_live"]
                    page.clock.fast_forward(16000)
                    expect(modal.locator(".btc-totals .market-metric").first).to_contain_text("0.00123456 BTC")
                    expect(modal.locator(".btc-totals .market-metric").last).to_contain_text("0.00000000 BTC")
                    page.locator("#modalActs").get_by_role("button", name="Close").click()
                    expect(box.get_by_placeholder("Bitcoin address")).to_have_value("draft destination")
                    expect(box.get_by_placeholder("0.00000000")).to_have_value("0.025")
                    page.locator('[data-tab="echange"]').click()
                    expect(exchange.locator(".btc-summary .btc-totals .market-metric").first).to_contain_text("0.00123456 BTC")
                    expect(exchange.get_by_role("button", name="Stop live balance")).to_be_visible()
                    page.clock.fast_forward(16000)
                    expect(exchange).to_contain_text("Last known balance")
                    expect(exchange).to_contain_text("Provider unavailable")
                    expect(exchange).to_contain_text("Retrying in")
                    assert len(checks) == 3
                    page.clock.fast_forward(32000)
                    expect(exchange).to_contain_text("Checked ")
                    expect(exchange).not_to_contain_text("Provider unavailable")
                    assert len(checks) == 4
                    page.locator('[data-tab="history"]').click()
                    page.clock.fast_forward(35000)
                    expect(box).to_be_hidden()
                    assert len(checks) == 4
                    with page.expect_response(lambda r: r.url.endswith("/account-poll")):
                        page.locator('[data-tab="bitcoin"]').click()
                    assert len(checks) == 5
                    expect(box.get_by_placeholder("Bitcoin address")).to_have_value("draft destination")
                    # A fresh page recovers consent from the wallet settings.
                    with page.expect_response(lambda r: r.url.endswith("/account-poll")):
                        page.reload()
                    assert len(checks) == 6
                    box.get_by_role("button", name="Stop live balance").click()
                    expect(box.get_by_role("button", name="Enable live balance")).to_be_visible()
                    assert wallet.state()["wallet"]["bitcoin_live"] is False
                    require_denied(wallet, "poll", active)
                    page.clock.fast_forward(35000)
                    with page.expect_response(lambda r: r.url.endswith("/account-status")):
                        box.get_by_role("button", name="Refresh balance").click()
                    assert len(checks) == 7 and checks[-1].endswith("/account-status")
                    if balance:
                        result = wallet.call("/api/bitcoin/account-status", active)
                        assert result["sats"] == 0 and result["address"] == address
                        print("Provider confirmed that the disposable account is empty.")
                    box.get_by_role("button", name="Use Bitcoin Core").click()
                    expect(box).to_contain_text("Prepare PSBT")
                    expect(box).to_contain_text("0.02000000 BTC")
                    assert core_checks
                    page.locator('[data-tab="echange"]').click()
                    expect(exchange).to_contain_text("Bitcoin Core · Separate account")
                    expect(exchange).to_contain_text("The built-in Bitcoin wallet has a separate balance.")
                    expect(exchange.locator(".qx-post")).to_have_count(0)
                    page.locator('[data-tab="bitcoin"]').click()
                    box.get_by_role("button", name="Use built-in Bitcoin").click()
                    expect(box).to_contain_text("Review payment")
                    expect(box).not_to_contain_text("0.02000000 BTC")
                    expect(box).to_contain_text("Balance not checked")
                    assert not errors
                    browser.close()
                wallet.call("/api/lock", {})
                require_denied(wallet, "receive", active)
                print("Checked backup, wallet binding, QR, account switching and lock.")
            finally:
                wallet.quit()
                wallet.out.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--screenshots", type=Path, metavar="FOLDER")
    mode.add_argument("--balance", action="store_true")
    check(**vars(parser.parse_args()))
