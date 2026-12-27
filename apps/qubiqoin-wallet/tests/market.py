"""Sign in a disposable desktop profile and publish to a loopback relay.

Requires built qubiqoin-market and qubiqoin-wallet. Set QBQ_MARKET_TEST_BIN
if the two binaries are in different folders. No public requests or money.
"""
from contextlib import ExitStack
from pathlib import Path
import json
import os
import socket
import subprocess
import tempfile
import time
from urllib.request import Request, build_opener, ProxyHandler

from playwright.sync_api import expect, sync_playwright
from walletctl import Wallet, PASSWORD_A, NO_WINDOW, exe


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-market-test-") as d, ExitStack() as stack:
        root = Path(d)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        api = f"http://127.0.0.1:{port}/v1/market"
        fx_path = root / "quote.json"

        def set_quote(age=0):
            fx_path.write_text(json.dumps([dict(at=int(time.time()) - age, cents=10000000, source=source)
                                           for source in ("bitstamp", "kraken")]), encoding="utf-8")

        set_quote()
        relay = subprocess.Popen([os.getenv("QBQ_MARKET_TEST_BIN") or exe("qubiqoin-market")],
                                 env=dict(os.environ, QBQ_MARKET_PORT=str(port), QBQ_MARKET_FX=str(fx_path),
                                          QBQ_MARKET_DATA=str(root / "book")),
                                 creationflags=NO_WINDOW)
        stack.callback(relay.wait, 8)
        stack.callback(relay.terminate)
        http = build_opener(ProxyHandler({}))

        def get():
            with http.open(api, timeout=5) as result:
                return json.load(result)

        for _ in range(60):
            try:
                assert get()["requests"] == []
                assert get()["fx"]["cents"] == 10000000
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise RuntimeError("Loopback relay failed to start")
        profile = root / "profile"
        main = profile / "mainnet"
        main.mkdir(parents=True)
        (main / "settings.json").write_text(json.dumps(dict(
            allow_inbound=False, upnp=False, first_run_done=True, auto_update=False,
            update_check_minutes=0, dna_mode="light", light_nodes=["http://127.0.0.1:44859"]
        )), encoding="utf-8")
        wallet = Wallet(str(profile), network="mainnet", dna_p2p=44857, dna_api=44858)
        stack.callback(wallet.quit)
        new = wallet.call("/api/wallets/create", dict(name="Local market test", password=PASSWORD_A))
        quiz = wallet.call("/api/wallets/backup-quiz", {})
        assert wallet.call("/api/wallets/confirm-backup", {
            "answers": [dict(position=p, token=new["tokens"][p-1]) for p in quiz["positions"]]
        })["ok"]
        pw = stack.enter_context(sync_playwright())
        browser = pw.chromium.launch()
        stack.callback(browser.close)
        page = browser.new_page(viewport=dict(width=1280, height=900), service_workers="block")
        errors = []
        sent = []
        fx_reads = []
        extra_rows = []
        sharing_choices = []
        check_ins = []
        resumed = []
        stops = []
        page.on("pageerror", lambda error: errors.append(type(error).__name__))

        def intercept(route):
            op = route.request.url.split("/")[-1]
            data = route.request.post_data_json
            if op == "feed":
                payload = get()
                # Browser-only presence fixture. Signed publications really go to
                # the local relay, but intercepting /post bypasses the native
                # receipt that activates heartbeats. The Rust tests exercise
                # real signed pulses. Never forward a check-in to production.
                if check_ins:
                    for section in ("requests", "activity"):
                        for entry in payload[section]:
                            entry["maker_online_until"] = check_ins[-1] + 90
                payload["requests"].extend(extra_rows)
                route.fulfill(json=payload)
            elif op == "fx":
                fx_reads.append(time.time())
                route.abort()
            elif op == "post":
                # Never call the production submission path, even on retry.
                assert set(data) == {"event", "wallet"}
                msg = json.dumps(data["event"], separators=(",", ":")).encode()
                req = Request(api, data=msg, headers={"Content-Type": "application/json",
                                                     "X-QBQ-Wallet": "native-v1"})
                with http.open(req, timeout=15) as result:
                    receipt = json.load(result)
                sent.append(receipt["id"])
                if len(sent) == 1:
                    route.fulfill(status=503, json={"error": "Lost receipt"})
                else:
                    route.fulfill(json=receipt)
            elif op == "sign":
                sharing_choices.append(data.get("presence", False))
                route.continue_()
            elif op == "presence" and data.get("stop") is True:
                assert set(data) == {"wallet", "stop"}
                stops.append(time.time())
                route.continue_()  # Local revocation does not contact the public relay.
            elif op == "presence" and data.get("confirmed") is True:
                assert set(data) == {"wallet", "id", "password", "confirmed"}
                assert len(stops) == 1 and data["password"] == PASSWORD_A and data["id"] in sent
                resumed.append(data["id"])
                check_ins.append(int(time.time()))
                route.fulfill(json={"ok": True, "enabled": True})
            elif op == "presence":
                assert set(data) == {"wallet"}
                assert sharing_choices[-1] is True and len(sent) == 5 and len(stops) == len(resumed)
                check_ins.append(int(time.time()))
                route.fulfill(json={"ok": True, "enabled": True})
            elif op in ("identity", "discard") or (op == "review" and data["action"]["kind"] == "publish"):
                route.continue_()
            else:
                errors.append("unexpected operation")
                route.abort()
        page.route("**/api/market/*", intercept)
        page.goto(wallet.page_url)
        page.locator('[data-tab="echange"]').click(timeout=30000)
        board = page.locator("#view-echange")
        expect(board).to_contain_text("No requests to sell QBQ", timeout=20000)
        assert not fx_reads
        expect(board.get_by_role("checkbox", name="Online only")).to_be_checked()
        expect(board).to_contain_text("$100,000.00")
        expect(board.get_by_role("button", name="Enable USD")).to_have_count(0)
        expect(board.get_by_role("button", name="Refresh", exact=True)).to_have_count(0)
        board.get_by_label("Request ID or public link").fill("QBQ/BTC sell 12.25 QBQ for 0.00012345 BTC 24h")
        board.get_by_role("button", name="Find", exact=True).click()
        expect(board.get_by_label("Expires in")).to_have_value("24")
        board.get_by_label("Request ID or public link").fill("QBQ/BTC sell 12.25 QBQ for 0.00012345 BTC 720h")
        board.get_by_role("button", name="Find", exact=True).click()
        page.locator("#modalActs").get_by_role("button", name="Replace", exact=True).click()
        expect(board.get_by_label("Expires in")).to_have_value("720")
        expect(board.get_by_label("Total QBQ")).to_have_value("12.25")
        expect(board.get_by_label("Total BTC")).to_have_value("0.00012345")
        assert not sent, "Draft import must never sign or submit a request"
        board.get_by_role("button", name="Sell QBQ", exact=True).click()
        expect(board.get_by_role("button", name="Use best bid")).to_be_disabled()
        board.get_by_label("Total QBQ").fill("12.25")
        board.get_by_label("Total BTC").fill("0.00012345")
        expect(board).to_contain_text("$12.35 total")
        ticket = board.locator(".qx-post")
        ticket.get_by_role("button", name="USD", exact=True).click()
        expect(ticket.get_by_label("Total USD")).to_have_value("12.35")
        # Switching display units must preserve the exact 0.00012345 BTC.
        ticket.get_by_role("button", name="BTC", exact=True).click()
        expect(ticket.get_by_label("Total BTC")).to_have_value("0.00012345")
        ticket.get_by_role("button", name="USD", exact=True).click()
        ticket.get_by_label("Total USD").fill("25.123")
        expect(ticket.get_by_role("button", name="Review request")).to_be_disabled()
        ticket.get_by_label("Total USD").fill("25.10")
        expect(ticket.locator("#qt-btc")).to_have_value("0.000251")
        ticket.get_by_role("button", name="Review request").click()
        expect(page.locator("#modalBody")).to_contain_text("12.25000000 QBQ for 0.00025100 BTC")
        page.locator("#modalActs").get_by_role("button", name="Back").click()
        assert not sent
        ticket.get_by_role("button", name="BTC", exact=True).click()
        ticket.get_by_label("Total BTC").fill("0.00012345")
        board.get_by_role("button", name="Quick Swap", exact=True).click()
        expect(board.get_by_label("Quick Swap amount")).to_be_visible()
        board.get_by_role("button", name="Trade", exact=True).click()
        expect(board.get_by_label("Total QBQ")).to_have_value("12.25")
        board.get_by_role("button", name="Review request").click()
        expect(page.locator("#modalBody")).to_contain_text("12.25000000 QBQ for 0.00012345 BTC")
        page.locator("#modalActs").get_by_role("button", name="Back").click()
        assert not get()["requests"]
        board.get_by_role("button", name="Review request").click()
        page.locator("#modalBody input").fill(PASSWORD_A)
        page.locator("#modalActs").get_by_role("button", name="Sign and submit").click()
        expect(board).to_contain_text("Receipt not confirmed", timeout=60000)
        board.get_by_role("button", name="Retry", exact=True).click()
        expect(board).to_contain_text("Request recorded", timeout=20000)
        expect(board).to_contain_text("Yours", timeout=10000)
        board.get_by_role("button", name="Settlement & refunds").click()
        expect(board).to_contain_text("Your active requests · 1")
        board.locator("button.public-line").first.click()
        expect(page.locator("#modalActs")).to_contain_text("Cancel request")
        page.locator("#modalActs").get_by_role("button", name="Close").click()
        board.get_by_role("button", name="Requests", exact=True).click()
        assert len(sent) == 2 and sent[0] == sent[1]
        data = get()
        assert len(data["requests"]) == 1 and data["price"] is None and not data["trades"]
        row = data["requests"][0]
        assert row["qbq_qubits"] == 1225000000 and row["btc_sats"] == 12345
        assert 30 * 86400 - 2 <= row["expires"] - row["created"] <= 30 * 86400
        page.locator('[data-tab="quickswap"]').click()
        swap = page.locator("#view-quickswap")
        expect(swap).to_contain_text("$100,000.00")
        swap.get_by_role("button", name="USD", exact=True).click()
        swap.get_by_label("Quick Swap amount").fill("12.345")
        expect(swap).to_contain_text("Unmatched · 0.00012345 BTC")
        set_quote(120)
        expect(swap.get_by_role("button", name="USD", exact=True)).to_be_disabled(timeout=25000)
        expect(swap.get_by_label("Quick Swap amount")).to_have_value("")
        swap.get_by_role("button", name="QBQ", exact=True).click()
        expect(swap).not_to_contain_text("$100,000.00")
        swap.get_by_label("Quick Swap amount").fill("12.25")
        expect(swap).to_contain_text("Unmatched · 12.25 QBQ")
        expect(swap).to_contain_text("Funded · 0 QBQ")
        swap.get_by_role("button", name="BTC", exact=True).click()
        swap.get_by_label("Quick Swap amount").fill("0.00012345")
        expect(swap).to_contain_text("Unmatched · 0.00012345 BTC")
        swap.get_by_role("button", name="Sell QBQ").click()
        swap.get_by_role("button", name="Request 0.00012345 BTC").click()
        expect(board.get_by_label("Total BTC")).to_have_value("0.00012345")
        board.get_by_role("button", name="Requests", exact=True).click()
        board.get_by_label("Request ID or public link").fill("https://qubiqoin.com/echange/#" + row["id"])
        board.get_by_role("button", name="Find", exact=True).click()
        expect(page.locator("#modalActs")).to_contain_text("Cancel request")
        expect(page.locator("#modalActs")).not_to_contain_text("Match request")
        page.locator("#modalActs").get_by_role("button", name="Close").click()

        # Display-only records stay inside this browser. Do not sign or publish them.
        # Two cheaper whole requests must beat a more expensive single exact match.
        for index, (quantity, sats) in enumerate([(10, 11000), (6, 6000), (4, 4000)], start=1):
            extra_rows.append(dict(row, id=f"{index:064x}", maker=f"{index + 10:064x}",
                                   qbq_qubits=quantity * 100000000, btc_sats=sats))
        page.locator('[data-tab="quickswap"]').click()
        set_quote()
        expect(swap).to_contain_text("$100,000.00", timeout=25000)
        swap.get_by_role("button", name="Buy QBQ", exact=True).click()
        swap.get_by_role("button", name="QBQ", exact=True).click()
        swap.get_by_label("Quick Swap amount").fill("10")
        expect(swap.get_by_role("checkbox", name="Online only")).to_be_checked()
        expect(swap.locator("button.public-line")).to_have_count(0)
        swap.get_by_role("checkbox", name="Online only").uncheck()
        expect(swap).to_contain_text("Exact amount · 10 QBQ in 2 requests")
        expect(swap.locator(".public-output")).to_contain_text("0.0001 BTC")
        expect(swap.locator(".public-choice")).to_have_count(2)
        swap.get_by_role("button", name="Max", exact=True).click()
        expect(swap.get_by_label("Quick Swap amount")).to_have_value("20")
        swap.get_by_role("slider").fill("50")
        expect(swap.get_by_label("Quick Swap amount")).to_have_value("10")
        swap.get_by_role("button", name="30%", exact=True).click()
        expect(swap.get_by_label("Quick Swap amount")).to_have_value("6")
        swap.locator("button.public-line").first.click()
        expect(swap.locator(".public-choice")).to_have_count(1)
        assert len(sent) == 2
        page.locator('[data-tab="echange"]').click()
        board.get_by_role("button", name="Buy QBQ", exact=True).click()
        board.get_by_label("Total QBQ").fill("5.5")
        board.get_by_role("button", name="Use best ask").click()
        expect(board.get_by_label("Total BTC")).to_have_value("0.000055")

        # Only a seller can split. Remainders stay in the first lots. Each
        # resulting request must pass the loopback relay's signature checks.
        assert sharing_choices == [False] and not check_ins
        lots = board.get_by_label("Allow partial matches")
        expect(lots).to_be_hidden()
        board.get_by_role("button", name="Sell QBQ", exact=True).click()
        expect(lots).to_have_value("1")
        lots.select_option("3")
        board.get_by_label("Total QBQ").fill("4.00000001")
        board.get_by_label("Total BTC").fill("0.00005999")
        review = board.get_by_role("button", name="Review request")
        expect(review).to_be_disabled()
        board.get_by_label("Total BTC").fill("0.00009001")
        share = board.get_by_role("checkbox", name="Show me online")
        expect(share).not_to_be_checked()
        share.check()
        review.click()
        modal = page.locator("#modalBody")
        expect(modal).to_contain_text("Lot 1 · 1.33333334 QBQ for 0.00003001 BTC")
        expect(modal).to_contain_text("Lot 2 · 1.33333334 QBQ for 0.00003000 BTC")
        expect(modal).to_contain_text("Lot 3 · 1.33333333 QBQ for 0.00003000 BTC")
        expect(modal).to_contain_text("public availability check-ins")
        assert len(sent) == 2 and not check_ins
        modal.locator('input[type="password"]').fill(PASSWORD_A)
        page.locator("#modalActs").get_by_role("button", name="Sign and submit").click()
        expect(board).to_contain_text("3 independent lots listed", timeout=90000)
        expect(board.locator(".qx-presence.online")).to_have_count(4, timeout=25000)
        assert sharing_choices == [False, True, True, True] and check_ins
        assert len(sent) == 5 and len(set(sent)) == 4
        actual = get()
        assert actual["settlement"] is False and not actual["trades"] and not actual["orders"]
        assert len(actual["requests"]) == 4
        by_id = {r["id"]: r for r in actual["requests"]}
        parts = [by_id[key] for key in sent[2:]]
        assert all(r["state"] == "open" and r["side"] == "sell" and r["maker"] == row["maker"]
                   and r.get("maker_online_until") is None for r in parts)
        assert len({r["expires"] for r in parts}) == 1
        assert [(r["qbq_qubits"], r["btc_sats"]) for r in parts] == [
            (133333334, 3001), (133333334, 3000), (133333333, 3000)]

        board.get_by_role("button", name="Requests", exact=True).click()
        expect(share).to_be_checked()
        expect(share).to_be_disabled()
        expect(lots).to_have_value("1")
        ladder = board.locator(".qx-book")
        expect(ladder.get_by_role("checkbox", name="Online only")).not_to_be_checked()
        expect(ladder.locator("button.public-line")).to_have_count(7)
        ladder.get_by_role("checkbox", name="Online only").click()
        expect(ladder.locator("button.public-line")).to_have_count(4)
        board.get_by_role("button", name="Stop sharing", exact=True).click()
        expect(board).to_contain_text("Check-ins stopped")
        expect(share).to_be_enabled()
        expect(share).not_to_be_checked()
        assert len(stops) == 1 and len(sent) == 5
        # Reopen a wallet with an expired public signal and funds unchanged.
        # An explicit confirmation resumes the signal without reposting.
        check_ins[-1] -= 100
        before = list(check_ins)
        page.goto(wallet.page_url)
        page.locator('[data-tab="echange"]').click(timeout=30000)
        signal = board.locator(".qx-my-signal")
        expect(signal).to_contain_text("Your last check-in expired", timeout=20000)
        expect(signal).to_contain_text("regardless of balance")
        expect(ladder.get_by_role("checkbox", name="Online only")).to_be_checked()
        expect(ladder.locator("button.public-line")).to_have_count(0)
        expect(share).not_to_be_checked()
        signal.get_by_role("button", name="Show online").click()
        expect(modal).to_contain_text("No coins move")
        page.locator("#modalActs").get_by_role("button", name="Back").click()
        assert not resumed and check_ins == before
        signal.get_by_role("button", name="Show online").click()
        modal.locator('input[type="password"]').fill(PASSWORD_A)
        page.locator("#modalActs").get_by_role("button", name="Show online").click()
        expect(signal).to_contain_text("Online", timeout=20000)
        expect(share).to_be_checked()
        expect(ladder.locator("button.public-line")).to_have_count(4)
        assert len(resumed) == 1 and len(sent) == 5
        board.get_by_role("button", name="Stop sharing", exact=True).click()
        expect(signal).to_contain_text("Sharing off")
        expect(share).not_to_be_checked()
        assert len(stops) == 2
        assert not fx_reads, "Unexpected direct price lookup"
        assert not errors, errors
        print("Desktop local signature, cancelled review, receipt retry, owner filtering and lookup passed.")
        print("Seller split, independent signed lots, presence opt-in, online filter and stop passed.")
        print("Expired check-in, explicit resumption, cancellation, no deposit or republication passed.")


if __name__ == "__main__":
    run()
