"""Desktop payment checks on a disposable copy of e2e_devnet.py's private wallets.

Use a funded e2e_devnet.py fixture (or QBQ_STUDIO_DATA). Pass --dev for
local UI files, or run against the test bin directory. --transfer adds a
private Devnet transfer.
"""
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import time
from urllib.parse import parse_qs, urlsplit

from playwright.sync_api import expect, sync_playwright
from walletctl import ApiError, Wallet, WORK, PASSWORD_A, PASSWORD_B


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-payments-") as root, sync_playwright() as pw:
        data = Path(root) / "qa"
        source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e"))
        shutil.copytree(source / "devnet", data / "devnet")
        settings = data / "devnet" / "settings.json"
        config = json.loads(settings.read_text())
        config.update(auto_update=False, allow_inbound=False, upnp=False, manual_peers=[], light_nodes=[])
        settings.write_text(json.dumps(config))
        browser = pw.chromium.launch()
        wallet = Wallet(str(data), dna_api=42881, dna_p2p=42880, dev="--dev" in sys.argv)
        try:
            wallet.wait("node", lambda s: s["chain"]["stage"] == "ready", 90)
            accounts = {a["name"]: a["id"] for a in wallet.state()["wallets"]}
            merchant, payer = accounts["Second wallet"], accounts["Main wallet"]
            wallet.call("/api/unlock", {"id": merchant, "password": PASSWORD_B})
            before = wallet.state()["wallet"]["receive"]["current"]
            initial = wallet.state()["wallet"]["receive"]["addresses"]
            for invalid in [{"wallet": payer}, {"amount": "0"}, {"amount": "2.000000001"},
                            {"amount": "4,25"}, {"label": "a\nb"}, {"lifetime": 1}]:
                req = {"wallet": merchant, "amount": "1", "label": "", "lifetime": 900}
                try:
                    wallet.call("/api/payments/invoice", {**req, **invalid})
                    raise AssertionError("Invalid invoice was accepted")
                except ApiError as err:
                    assert err.status == 400
            assert wallet.state()["wallet"]["receive"]["addresses"] == initial
            page = browser.new_page(viewport={"width": 1390, "height": 970})
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.goto(wallet.page_url)

            def tab(name):
                page.locator(f'[data-tab="{name}"]').click()
                expect(page.locator("#view-" + name)).to_be_visible()

            tab("qpay")
            page.fill("#qpayAmount", "0.01000001")
            page.fill("#qpayLabel", "<b>Order & 1</b>")
            with page.expect_request("**/api/qr?d=qubiqoin*") as request:
                page.click("#qpayCreate")
            expect(page.locator("#qpayQr svg")).to_be_visible(timeout=20000)
            expect(page.locator("#qpayPreview")).to_contain_text("<b>Order & 1</b>")
            with page.expect_download(timeout=6000) as download:
                page.get_by_role("button", name="Save QR", exact=True).click()
            assert Path(download.value.path()).read_bytes()[:8] == bytes.fromhex("89504e470d0a1a0a")
            uri = parse_qs(urlsplit(request.value.url).query)["d"][0]
            inv = wallet.state()["wallet"]["payments"]["invoices"][0]
            assert uri.startswith("qubiqoin:" + inv["address"] + "?amount=0.01000001&id=" + inv["id"])
            assert inv["amount"] == 1000001 and inv["address"] != before
            assert wallet.state()["wallet"]["receive"]["current"] == before
            assert wallet.call("/api/payments/incoming")["wallet"] == merchant
            print("Created invoice and encoded URI locally", flush=True)
            page.locator("#qpaySummary button").first.click()
            expect(page.locator("#qverifyResult")).to_contain_text("Awaiting payment")
            page.fill("#qverifyId", uri.replace("amount=0.01000001", "amount=1"))
            page.click("#qverifyCheck")
            expect(page.locator("#qverifyResult")).to_contain_text("Unrecognized request")
            page.fill("#qverifyId", uri)
            page.click("#qverifyCheck")
            expect(page.locator("#qverifyResult")).to_contain_text("Awaiting payment")
            w = wallet.state()["wallet"]
            confirmed = {tx["id"] for tx in w["history"] if tx["state"] == "confirmed" and tx["direction"] == "in"}
            historic = next(o for o in w["payments"]["outputs"] if o["id"] in confirmed)
            page.fill("#qverifyId", historic["id"])
            page.click("#qverifyCheck")
            expect(page.locator("#qverifyResult")).to_contain_text("confirmed")
            page.select_option("#qverifyInvoice", inv["id"])
            expect(page.locator("#qverifyResult")).to_contain_text("No matching payment")
            tab("qalert")
            expect(page.locator("#qalertHistory")).to_contain_text("New receiving address")
            for width in [390, 1440]:
                page.set_viewport_size({"width": width, "height": 920})
                for name in ["qalert", "qpay", "qverify"]:
                    tab(name)
                    assert page.locator("#page").evaluate("el => el.scrollWidth <= el.clientWidth + 1"), (name, width)
            wallet.call("/api/lock", {})
            expect(page.locator("#qpayList")).to_be_empty(timeout=10000)
            try:
                wallet.call("/api/payments/incoming")
                raise AssertionError("A locked wallet exposed incoming payments")
            except ApiError as err:
                assert err.status == 423
            wallet.call("/api/unlock", {"id": merchant, "password": PASSWORD_B})
            assert wallet.state()["wallet"]["payments"]["invoices"][0] == inv
            wallet.call("/api/unlock", {"id": payer, "password": PASSWORD_A})
            assert wallet.state()["wallet"]["payments"]["invoices"] == []
            expect(page.locator("#qverifyId")).to_have_value("")
            expect(page.locator("#walletChip")).to_contain_text("Main wallet", timeout=10000)
            assert wallet.state()["wallet"]["balance"]["available"] >= 3000000, "A funded private QA fixture is required"
            tab("split")
            split = page.locator("#view-split")
            addresses = split.get_by_label("Recipient", exact=True)
            addresses.nth(0).fill(before)
            addresses.nth(1).fill(before)
            split.get_by_label("Split amount").fill("0.02000001")
            split.get_by_role("button", name="Divide equally").click()
            amounts = split.get_by_label("Amount", exact=True)
            expect(amounts.nth(0)).to_have_value("0.01000001")
            expect(amounts.nth(1)).to_have_value("0.01000000")
            page.click("#splitReview")
            expect(page.locator("#toast")).to_contain_text("same address")
            assert wallet.state()["plan"] is None
            addresses.nth(1).fill(inv["address"])
            page.click("#splitReview")
            expect(page.locator("#signBtn")).to_be_disabled(timeout=10000)
            plan = wallet.state()["plan"]
            assert [r["address"] for r in plan["detail"]["split"]] == [before, inv["address"]]
            assert [r["amount"] for r in plan["detail"]["split"]] == [1000001, 1000000]
            assert plan["detail"]["total"] == plan["fee"] + 2000001
            page.get_by_role("button", name="Discard", exact=True).last.click()
            expect(page.locator("#modal")).to_be_hidden()
            deadline = int(time.time()) + 3
            temporary = wallet.call("/api/send/plan", {
                "recipient": inv["address"], "amount": "0.01", "invoice_expires": deadline,
                "fee_rate": wallet.call("/api/send/options")["rates"]["normal"],
            })
            time.sleep(max(0, deadline - time.time() + 0.2))
            try:
                wallet.call("/api/send/execute", {"id": temporary["id"], "acknowledged": True})
                raise AssertionError("Signing started after invoice expiry")
            except ApiError as err:
                assert "expired" in str(err)
            wallet.call("/api/send/discard", {})
            print("Checked duplicate rejection, exact split review, expiry at signing", flush=True)
            tab("send")
            page.fill("#sendTo", uri + "&amount=1")
            expect(page.locator("#sendGuard")).to_contain_text("Cannot use this request")
            page.fill("#sendTo", uri)
            expect(page.locator("#resolvedAddr")).to_have_text(inv["address"])
            expect(page.locator("#sendAmt")).to_have_value("0.01000001")
            expect(page.locator("#sendAmt")).not_to_be_editable()
            expect(page.locator("#maxBtn")).to_be_disabled()
            page.click("#reviewBtn")
            expect(page.locator("#signBtn")).to_be_visible(timeout=30000)
            plan = wallet.state()["plan"]
            assert plan["invoice_expires"] == inv["expires"]
            assert plan["detail"]["address"] == inv["address"] and plan["detail"]["amount"] == inv["amount"]
            assert not errors, errors
            print("Checked lock isolation, invoice persistence, mobile layout and send review", flush=True)
            if "--transfer" in sys.argv:
                wallet.call("/api/send/execute", {"id": plan["id"], "acknowledged": True})
                s, _ = wallet.wait("signing", lambda state: state["signing"]["outcome"], 600)
                outcome = s["signing"]["outcome"]
                assert outcome["result"] == "sent", outcome.get("message")
                wallet.call("/api/wallets/use", {"id": merchant})
                incoming = wallet.call("/api/payments/incoming")
                assert any(o["id"] == outcome["txid"] and o["address"] == inv["address"]
                           and o["value"] == inv["amount"] for o in incoming["outputs"])
                page.reload()
                tab("qpay")
                expect(page.locator("#qpaySummary .pill")).to_have_text("Pending", timeout=10000)
                expect(page.locator("#qpayQr")).to_have_count(0)
                tab("qverify")
                page.select_option("#qverifyInvoice", inv["id"])
                page.fill("#qverifyId", outcome["txid"])
                page.click("#qverifyCheck")
                expect(page.locator("#qverifyResult")).to_contain_text("Pending payment to this address")
                expect(page.locator("#qverifyResult")).not_to_contain_text("Paid")
                tab("qalert")
                expect(page.locator("#qalertHistory")).to_contain_text("Incoming payment pending")
                assert not errors, errors
                print("Matched private Devnet mempool transaction without reporting confirmation", flush=True)
        finally:
            browser.close()
            wallet.quit()


if __name__ == "__main__":
    run()
