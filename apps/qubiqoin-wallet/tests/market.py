"""Check the real empty-wallet signing guard, then simulate successful UI receipts.

Requires built qubiqoin-market and qubiqoin-wallet. Set QBQ_MARKET_TEST_BIN
if the two binaries are in different folders. The loopback relay supplies quotes.
Positive signatures and approvals are covered by the native Rust market tests.
No public requests, real balances or market writes.
"""
from contextlib import ExitStack
from pathlib import Path
import json
import os
import socket
import subprocess
import tempfile
import time
from urllib.request import build_opener, ProxyHandler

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
        posted = {}

        def get():
            with http.open(api, timeout=5) as result:
                board = json.load(result)
            assert not board["requests"] and not board["activity"]
            for section in ("requests", "activity"):
                board[section] = [dict(row) for row in posted.values()]
            return board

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
        other_online = False
        cancelled = set()
        matched = []
        reviewed = {}
        sign_attempts = []
        check_ins = []
        # A publication may succeed without an immediate online signal.
        first_check_in_lost = True
        page.on("pageerror", lambda error: errors.append(type(error).__name__))

        def intercept(route):
            nonlocal first_check_in_lost
            op = route.request.url.split("/")[-1]
            data = route.request.post_data_json
            if op == "feed":
                payload = get()
                # Fixtures are browser-only. Never forward a check-in.
                if check_ins:
                    for section in ("requests", "activity"):
                        for entry in payload[section]:
                            entry["maker_online_until"] = check_ins[-1] + 90
                for section in ("requests", "activity"):
                    payload[section].extend(dict(row, maker_online_until=payload["time"] + 90
                                                 if other_online else None) for row in extra_rows)
                    payload[section].extend(matched)
                payload["requests"] = [r for r in payload["requests"] if r["id"] not in cancelled]
                for entry in payload["activity"]:
                    if entry["id"] in cancelled:
                        entry.update(state="cancelled", maker_online_until=None)
                route.fulfill(json=payload)
            elif op == "fx":
                fx_reads.append(time.time())
                route.abort()
            elif op == "post":
                # Never call the production submission path, even on retry.
                assert set(data) == {"event", "wallet"}
                event = data["event"]
                assert set(event) == {"token", "action"}
                token = event["token"]
                assert token in sign_attempts and event["action"] == reviewed[token]["action"]
                action = event["action"]
                key = token * 2
                posted.setdefault(key, dict(id=key, maker=reviewed[token]["owner"], taker=None,
                    maker_online_until=None, state="open", updated=int(time.time()),
                    **{k: action[k] for k in ("side", "qbq_qubits", "btc_sats", "created", "expires")}))
                receipt = dict(ok=True, id=key, request_id=key)
                sent.append(receipt["id"])
                if len(sent) == 1:
                    route.fulfill(status=503, json={"error": "Lost receipt"})
                else:
                    route.fulfill(json=receipt)
            elif op == "sign":
                assert set(data) == {"wallet", "password", "token", "confirmed"}
                token = data["token"]
                # The displayed 100 QBQ never reached the native wallet. The
                # signer must reject the draft before fetching any public data.
                response = route.fetch()
                assert response.status == 400
                assert "exceed the available QBQ balance" in response.json()["error"]
                assert "event" not in response.json()
                sign_attempts.append(token)
                # Continue exercising the UI with a deliberately unsigned,
                # non-wire fixture. Only the local interceptor accepts it.
                route.fulfill(json={"event": dict(token=token, action=reviewed[token]["action"])})
            elif op == "presence":
                assert set(data) == {"wallet"} and len(sent) in (2, 5)
                if first_check_in_lost:
                    first_check_in_lost = False
                    route.fulfill(status=503, json={"error": "Check-in interrupted"})
                else:
                    check_ins.append(int(time.time()))
                    route.fulfill(json={"ok": True, "enabled": True})
            elif op == "review" and data["action"]["kind"] == "publish":
                response = route.fetch()
                assert response.ok
                review = response.json()
                reviewed[review["token"]] = review
                route.fulfill(response=response)
            elif op in ("identity", "discard"):
                route.continue_()
            else:
                errors.append("unexpected operation")
                route.abort()
        # This display-only value must not authorize native signatures.
        def state_fixture(route):
            state = route.fetch().json()
            if state.get("wallet"):
                state["wallet"]["balance"].update(spendable=10000000000, confirmed_spendable=10000000000)
            route.fulfill(json=state)
        page.route("**/api/state", state_fixture)
        page.route("**/api/bitcoin/*", lambda route: route.abort())
        page.route("**/api/bitcoin/account-status", lambda route: route.fulfill(json=dict(
            address="bc1q" + "q"*38, network="bitcoin", sats=100000, pending=990000)))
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
        ticket.get_by_label("Total QBQ").fill("100.00000001")
        expect(ticket.get_by_role("button", name="Review request")).to_be_disabled()
        expect(ticket).to_contain_text("Exceeds 100 QBQ")
        ticket.get_by_label("Total QBQ").fill("12.25")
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
        assert not get()["requests"] and not sign_attempts and not check_ins
        assert first_check_in_lost
        board.get_by_role("button", name="Review request").click()
        page.locator("#modalBody input").fill(PASSWORD_A)
        page.locator("#modalActs").get_by_role("button", name="Sign and submit").click()
        expect(board).to_contain_text("Receipt not confirmed", timeout=60000)
        assert first_check_in_lost and len(sign_attempts) == 1
        board.get_by_role("button", name="Retry", exact=True).click()
        expect(board).to_contain_text("Request recorded", timeout=20000)
        expect(board).to_contain_text("Yours", timeout=10000)
        expect(board.locator(".qx-my-signal")).to_contain_text("Awaiting check-in")
        assert not first_check_in_lost and not check_ins and len(sign_attempts) == 1
        expect(board.get_by_role("button", name="Retry", exact=True)).to_have_count(0)
        expect(board.get_by_role("button", name="Requests", exact=True)).to_have_count(0)
        activity = board.get_by_role("button", name="Activity", exact=True)
        settlement = board.get_by_role("button", name="Settlement & refunds", exact=True)
        panel = board.locator(".qx-panel")
        ticket.get_by_label("Total QBQ").fill("2.5")
        board.get_by_label("Request ID or public link").fill("unchanged")
        board.locator(".qx-filters").get_by_role("button", name="Sell", exact=True).click()
        expect(board.locator(".qx-filters button").last).to_have_attribute("aria-pressed", "true")
        page.evaluate("""() => {
          const root=document.querySelector('#view-echange');
          window.deskBefore=['.qx-desk','.qx-chart','.qx-book','.qx-ticket','#qt-qbq','.public-search input']
            .map(s=>root.querySelector(s));
        }""")
        activity.click()
        expect(panel).to_be_visible()
        expect(panel.get_by_role("button", name="Close panel")).to_be_focused()
        panel.get_by_role("button", name="Mine", exact=True).click()
        panel.get_by_label("Filter activity by request ID").fill("unknown")
        expect(panel).to_contain_text("No matching records.")
        page.keyboard.press("Escape")
        expect(activity).to_be_focused()
        expect(panel).to_be_hidden()
        expect(ticket.get_by_label("Total QBQ")).to_have_value("2.5")
        expect(board.get_by_label("Request ID or public link")).to_have_value("unchanged")
        expect(board.locator(".qx-filters button").last).to_have_attribute("aria-pressed", "true")
        assert page.evaluate("window.deskBefore.every(e=>e?.isConnected)")
        board.locator(".qx-filters").get_by_role("button", name="All", exact=True).click()
        settlement.click()
        expect(board).to_contain_text("Your active requests · 1")
        panel.locator("button.public-line").first.click()
        expect(page.locator("#modalActs")).to_contain_text("Cancel request")
        page.keyboard.press("Escape")
        expect(page.locator("#modalBody")).not_to_be_visible()
        expect(panel).to_be_visible()
        expect(panel.locator("button.public-line").first).to_be_focused()
        panel.get_by_role("button", name="Close panel").click()
        expect(settlement).to_be_focused()
        expect(panel).to_be_hidden()
        assert page.evaluate("window.deskBefore.every(e=>e?.isConnected)")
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
        expect(panel).to_be_hidden()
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
        expect(swap.locator(".public-choice")).to_have_count(0)
        other_online = True
        expect(swap).to_contain_text("Exact amount · 10 QBQ in 2 requests", timeout=25000)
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

        # Only a seller can split. Remainders stay in the first lots.
        other_online = False
        assert len(sign_attempts) == 1 and not check_ins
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
        expect(board.get_by_role("checkbox", name="Show me online")).to_have_count(0)
        review.click()
        modal = page.locator("#modalBody")
        expect(modal).to_contain_text("Lot 1 · 1.33333334 QBQ for 0.00003001 BTC")
        expect(modal).to_contain_text("Lot 2 · 1.33333334 QBQ for 0.00003000 BTC")
        expect(modal).to_contain_text("Lot 3 · 1.33333333 QBQ for 0.00003000 BTC")
        expect(modal).to_contain_text("automatically signs public availability check-ins")
        expect(modal).to_contain_text("90 seconds")
        expect(modal).to_contain_text("Locked by requests · 0 BTC / 0 QBQ")
        expect(modal).to_contain_text("Requested from you · 4.00000001 QBQ")
        expect(modal.locator('input[type="password"]')).to_have_count(1)
        assert len(sent) == 2 and not check_ins
        modal.locator('input[type="password"]').fill(PASSWORD_A)
        page.locator("#modalActs").get_by_role("button", name="Sign and submit").click()
        expect(board).to_contain_text("3 independent lots listed", timeout=90000)
        expect(board.locator(".qx-book .qx-presence.online")).to_have_count(4, timeout=25000)
        assert len(set(sign_attempts)) == len(sign_attempts) == 4 and len(check_ins) == 1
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

        expect(panel).to_be_hidden()
        expect(lots).to_have_value("1")
        expect(board.locator(".qx-funding")).to_contain_text("16.25000001 QBQ · Spendable 100 QBQ")
        ticket.get_by_role("button", name="Max", exact=True).click()
        expect(ticket.get_by_label("Total QBQ")).to_have_value("83.74999999")
        ticket.get_by_label("Total QBQ").fill("83.75")
        ticket.get_by_label("Total BTC").fill("0.0002")
        expect(review).to_be_disabled()
        expect(ticket).to_contain_text("Exceeds 83.74999999 QBQ")
        board.get_by_role("button", name="Buy QBQ", exact=True).click()
        expect(review).to_be_disabled()
        expect(ticket).to_contain_text("Refresh your Bitcoin balance")
        ladder = board.locator(".qx-book")
        expect(ladder.get_by_role("checkbox", name="Online only")).not_to_be_checked()
        expect(ladder.locator("button.public-line")).to_have_count(7)
        ladder.get_by_role("checkbox", name="Online only").click()
        expect(ladder.locator("button.public-line")).to_have_count(4)
        expect(board.locator(".qx-my-signal")).to_contain_text("Online")
        # Simulate a reopened wallet with a legacy order. Only a signed
        # check-in reflected in a fresh feed can make these rows visible.
        check_ins[-1] -= 100
        page.goto(wallet.page_url)
        page.locator('[data-tab="echange"]').click(timeout=30000)
        signal = board.locator(".qx-my-signal")
        expect(signal).to_contain_text("Awaiting check-in", timeout=20000)
        expect(ladder.get_by_role("checkbox", name="Online only")).to_be_checked()
        expect(ladder.locator("button.public-line")).to_have_count(0)
        expect(board.get_by_role("button", name="Show online")).to_have_count(0)
        expect(board.get_by_role("button", name="Stop sharing")).to_have_count(0)
        expect(modal).not_to_be_visible()
        # Model the native worker's independent retry. No second password,
        # no refresh click and no second publication.
        check_ins.append(int(time.time()))
        expect(signal).to_contain_text("Online", timeout=25000)
        expect(ladder.locator("button.public-line")).to_have_count(4)
        assert len(check_ins) == 2 and len(sign_attempts) == 4 and len(sent) == 5
        assert set(by_id) == {r["id"] for r in get()["requests"]}
        # Browser-only journal fixture. A cancelled sell no longer counts.
        # A taker uses the opposite of the maker's side, once per request.
        cancelled.add(row["id"])
        for i, side in enumerate(("buy", "sell"), start=40):
            matched.append(dict(row, id=f"{i:064x}", maker=f"{i+10:064x}", side=side,
                                state="matched", taker=row["maker"], qbq_qubits=200000000, btc_sats=50000))
        set_quote()
        page.goto(wallet.page_url)
        page.locator('[data-tab="echange"]').click(timeout=30000)
        funding = board.locator(".qx-funding")
        expect(funding).to_contain_text("Sell requests · 6.00000001 QBQ", timeout=20000)
        expect(funding).to_contain_text("Buy requests · 0.0005 BTC ≈ $50.00")
        expect(funding).to_contain_text("Locked by requests · 0 BTC / 0 QBQ")
        board.get_by_role("button", name="Buy QBQ", exact=True).click()
        expect(ticket.get_by_role("button", name="Max", exact=True)).to_be_disabled()
        page.locator('[data-tab="bitcoin"]').click()
        page.get_by_role("button", name="Refresh balance", exact=True).click()
        expect(page.locator("#view-bitcoin")).to_contain_text("0.00100000 BTC")
        page.locator('[data-tab="echange"]').click()
        expect(funding).to_contain_text("Spendable 0.001 BTC ≈ $100.00")
        expect(board.locator(".btc-allocation")).to_contain_text("0.00050000 BTC")
        expect(board.locator(".btc-allocation")).to_contain_text("For new requests")
        expect(board.locator(".swap-qbq .qbq-allocation")).to_contain_text("6.00000001 QBQ")
        ticket.get_by_role("button", name="Max", exact=True).click()
        expect(ticket.get_by_label("Total BTC")).to_have_value("0.0005")
        ticket.get_by_label("Total QBQ").fill("10")
        expect(review).to_be_enabled()
        ticket.get_by_label("Total BTC").fill("0.00050001")
        expect(review).to_be_disabled()
        expect(ticket).to_contain_text("Exceeds 0.0005 BTC")
        ticket.get_by_role("button", name="30%", exact=True).click()
        expect(ticket.get_by_label("Total BTC")).to_have_value("0.00015")
        assert len(sign_attempts) == 4 and len(sent) == 5
        assert not fx_reads, "Unexpected direct price lookup"
        assert not errors, errors
        print("Native empty-wallet signing refusal, cancelled review and simulated receipt retry passed.")
        print("Seller split, independent simulated lots, automatic presence and online filter passed.")
        print("Lost and expired check-ins recovered without another prompt or republication.")


if __name__ == "__main__":
    run()
