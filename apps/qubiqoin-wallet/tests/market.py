"""Local, disposable desktop profile. No real funds, public market or mining.

Exercise the native Mainnet policy, then use browser-only fixtures to verify
the locked quote review and the archive's idempotent cancellation retry.
Native checks live in src/market.rs and src/market/locked.rs.
"""
from contextlib import ExitStack
from pathlib import Path
import json
import tempfile
import time

from playwright.sync_api import expect, sync_playwright
from walletctl import ApiError, Wallet, PASSWORD_A


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-archive-test-") as d, ExitStack() as stack:
        root = Path(d)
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
        active = {"wallet": new["id"]}
        identity = wallet.call("/api/market/identity", active)
        assert identity["enabled"] is False
        owner = identity["owner"]
        at = int(time.time())

        def deny(op, **fields):
            try:
                wallet.call("/api/market/" + op, dict(active, **fields))
            except ApiError as e:
                assert e.status == 400 and "only accepts cancellation" in e.message, e
                return
            raise AssertionError("Expected native Mainnet policy to reject " + op)

        # The production binary must reject funding, even from an older UI.
        status = wallet.call("/api/market/funding", dict(active, op="status"))
        assert status["new_deposits"] is False and not status["jobs"]
        for op in ("review", "lock", "sign", "fund"):
            try:
                wallet.call("/api/market/funding", dict(active, op=op, token="f"*64,
                            confirmed=True, side="buy", qbq_qubits=400000000, btc_sats=4143, ttl=604800))
            except ApiError as e:
                assert e.status == 400 and "New market deposits are disabled" in e.message, e
            else:
                raise AssertionError("A stale funding call was accepted")
        deny("presence")
        for kind in ("publish", "match"):
            action = dict(kind=kind, id="" if kind == "publish" else "a"*64, side="sell",
                          qbq_qubits=150000, btc_sats=3000, nonce="b"*32, created=at, expires=at+3600)
            deny("review", action=action)
            deny("post", event=dict(action=action, token="a"*64))

        own = dict(id="a"*64, maker=owner, taker=None, side="sell", state="open",
                   qbq_qubits=150000, btc_sats=3000, created=at, updated=at,
                   expires=at+3600, maker_online_until=None)
        other = dict(own, id="b"*64, maker="c"*64)
        closed = dict(own, id="d"*64, maker="e"*64, state="cancelled")
        errors, attempts, signatures = [], [], []
        reviewed = {}
        invalid = False
        page.on("pageerror", lambda error: errors.append(str(error)))

        def intercept(route):
            op = route.request.url.split("/")[-1]
            if op.startswith("locked?"):
                assert route.request.method == "GET"
                t = int(time.time())
                quote = dict(id="5"*64, side="sell", owner="6"*64, txid="9"*64,
                             vout=0, qbq_qubits=100000000, btc_sats=10000, created=t,
                             expires=t+3600, unlock=t+50*86400, confirmations=7, checked_at=t)
                route.fulfill(json=dict(version=2, network="mainnet", pair="QBQ/BTC", mode="locked_quotes",
                                       settlement=False, time=t, qbq_ready=True, btc_ready=True,
                                       quotes=[quote], deposits=[], owned=[]))
                return
            data = route.request.post_data_json
            assert data["wallet"] == active["wallet"]
            if op == "funding":
                assert data["op"] == "status"
                route.fulfill(json=dict(jobs=[], max_qbq=None, unreadable=0))
                return
            if op == "feed":
                payload = dict(version=1, network="mainnet", pair="QBQ/BTC", mode="cancel_only",
                               settlement=False, price=None, time=int(time.time()), history=[],
                               orders=[], trades=[], requests=[own] if invalid else [],
                               activity=[closed], legacy_requests=[other])
                if attempts:
                    payload["activity"].append(dict(own, state="cancelled"))
                else:
                    payload["legacy_requests"].append(own)
                route.fulfill(json=payload)
            elif op == "identity":
                route.fulfill(json=identity)
            elif op == "review":
                assert data["action"]["kind"] == "cancel" and data["action"]["id"] == own["id"]
                reviewed.update(owner=owner, maker=owner, action=data["action"], token="f"*32)
                route.fulfill(json=reviewed)
            elif op == "discard":
                assert data["token"] == reviewed["token"]
                route.fulfill(json={"ok": True})
            elif op == "sign":
                assert data["confirmed"] is True and data["token"] == reviewed["token"]
                assert data["password"] == PASSWORD_A
                ticket = dict(action=reviewed["action"], token="8"*64)
                signatures.append(ticket)
                route.fulfill(json=dict(id="7"*64, event=ticket, enabled=False))
            elif op == "post":
                assert data["event"] == signatures[0]
                attempts.append(data["event"])
                if len(attempts) == 1:
                    route.fulfill(status=503, json={"error": "Lost receipt"})
                else:
                    route.fulfill(json=dict(ok=True, id="7"*64, request_id=own["id"]))
            elif op == "verify":
                assert data["id"] == own["id"]
                route.fulfill(json=dict(own, verified_signatures=True, settlement=False))
            else:
                errors.append("unexpected operation " + op)
                route.abort()

        locked_ops = []

        def locked_submit(route):
            fields = route.request.post_data_json
            assert fields["wallet"] == active["wallet"]
            locked_ops.append(fields["op"])
            if fields["op"] == "discard":
                assert fields["token"] == "e"*64
                route.fulfill(json=dict(ok=True))
                return
            assert fields["op"] == "review" and fields["kind"] == "list"
            assert fields["btc_sats"] == 12345 and fields["qbq_qubits"] == 500000000
            assert fields["txid"] == "7"*64 and fields["vout"] == 2 and fields["ttl"] == 3600
            assert fields["side"] == "buy" and fields["unlock"] == at + 86400
            assert "password" not in fields and "owner" not in fields
            terms = dict(side="buy", owner="02"+"8"*64, txid="7"*64, vout=2,
                         btc_sats=12345, qbq_qubits=500000000, unlock=at+86400,
                         created=at, expires=at+3600)
            route.fulfill(json=dict(id="4"*64, token="e"*64, intent=dict(
                version=2, kind="list", terms=terms, at=at, counter="")))

        page.route("**/api/market/*", intercept)
        page.route("**/api/market/locked/submit", locked_submit)
        page.route("**/api/bitcoin/*", lambda route: route.abort())
        page.goto(wallet.page_url)
        page.locator('[data-tab="echange"]').click(timeout=30000)
        archive = page.locator("#market-archive")
        expect(archive).to_contain_text("Request archive", timeout=20000)
        expect(archive).to_contain_text("Cancellations only")
        book = archive.locator(".locked-book")
        expect(book).to_contain_text("0.00010000 BTC")
        expect(book.locator(".xt-chart")).to_be_visible()
        expect(book.locator(".xt-ticket")).to_be_visible()
        expect(book.locator(".xt-book .xt-quote")).to_have_count(1)
        geometry = book.locator(".xt-workspace").bounding_box()
        ticket = book.locator(".xt-ticket")
        expect(book).to_contain_text("Quotes only · Trading unavailable")
        expect(ticket.locator("input[type=password], .xtt-existing")).to_have_count(0)
        ticket.get_by_text("Find quotes", exact=True).click()
        expect(ticket).to_contain_text("Matching quotes cannot be traded")
        assert book.locator(".xt-workspace").bounding_box() == geometry
        ticket.get_by_text("Calculator", exact=True).click()
        book.locator(".xt-book .xt-quote").click()
        modal = page.locator("#modalBody")
        expect(modal).to_contain_text("This quote cannot be traded")
        expect(modal).to_contain_text("Only the seller")
        expect(modal).to_contain_text("Earliest owner return")
        expect(modal.locator("input")).to_have_count(0)
        modal.locator("summary").click()
        expect(modal).to_contain_text("9"*64 + ":0")
        page.locator("#modalActs").get_by_role("button", name="Done").click()
        book.get_by_role("button", name="Use best ask").click()
        ticket.get_by_role("button", name="View matching quote").click()
        expect(modal).to_contain_text("Do not send BTC")
        page.locator("#modalActs").get_by_role("button", name="Done").click()
        assert not locked_ops and not attempts
        book.locator(".lq-existing summary").click()
        book.get_by_role("button", name="List existing lock").click()
        expect(modal).to_contain_text("No eligible QBQ output")
        modal.get_by_label("Expires in").select_option("3600")
        modal.get_by_label("Bitcoin transaction ID").fill("7"*64)
        modal.get_by_label("Output index").fill("2")
        modal.get_by_label("Lock time (Unix seconds)").fill(str(at+86400))
        # A previously inspected offer may not prefill any listing.
        expect(modal.get_by_label("Requested QBQ")).to_have_value("")
        expect(modal.get_by_label("Exact locked BTC")).to_have_value("")
        modal.get_by_label("Requested QBQ").fill("5")
        modal.get_by_label("Exact locked BTC").fill("0.00012345")
        page.locator("#modalActs").get_by_role("button", name="Review quote").click()
        expect(modal).to_contain_text("mempool.space")
        expect(modal).to_contain_text("5.00000000 QBQ for 0.00012345 BTC")
        page.locator("#modalActs").get_by_role("button", name="Back").click()
        archive.locator(".xt-legacy summary").click()
        archive = archive.locator(".archive-layout")
        expect(archive).to_contain_text("Your record")
        expect(archive).not_to_contain_text("Quick Swap")
        expect(archive).not_to_contain_text("Publish request")
        expect(archive).not_to_contain_text("Buy QBQ")
        expect(archive.locator(".request-breakdown, .qx-post, .qx-book")).to_have_count(0)
        expect(page.locator('[data-tab="quickswap"]')).to_have_count(0)
        expect(archive.locator(".archive-row")).to_have_count(1)
        archive.get_by_role("button", name="All", exact=True).click()
        expect(archive.locator(".archive-row")).to_have_count(3)
        cancel = archive.get_by_role("button", name="Cancel request")
        expect(cancel).to_have_count(1)
        archive.get_by_label("Search request archive").fill("https://qubiqoin.com/exchange/#" + own["id"])
        expect(archive.locator(".archive-row")).to_have_count(1)
        archive.get_by_role("button", name="Details").click()
        modal = page.locator("#modalBody")
        modal.get_by_role("button", name="Check signatures").click()
        expect(modal).to_contain_text("Signatures verified")
        page.locator("#modalActs").get_by_role("button", name="Done").click()
        cancel.click()
        page.locator("#modalActs").get_by_role("button", name="Back").click()
        assert not signatures and not attempts
        cancel.click()
        expect(modal).to_contain_text(own["id"])
        modal.get_by_label("Wallet password").fill(PASSWORD_A)
        page.locator("#modalActs").get_by_role("button", name="Sign cancellation").click()
        expect(archive).to_contain_text("Receipt not confirmed")
        archive.get_by_role("button", name="Retry cancellation").click()
        expect(archive).to_contain_text("Request cancelled")
        expect(archive.locator(".archive-label")).to_have_text("Cancelled")
        expect(cancel).to_have_count(0)
        assert attempts == signatures * 2 and len(signatures) == 1
        invalid = True
        archive.get_by_role("button", name="Refresh", exact=True).click()
        expect(archive).to_contain_text("Archive unavailable")
        expect(archive.locator(".archive-row")).to_have_count(0)
        expect(page.locator("#market-archive").get_by_role("button", name="Add Bitcoin")).to_be_visible()
        assert locked_ops == ["review", "discard"], locked_ops
        assert not errors, errors
        print("Native cancel-only policy, archive filtering, signature review and single-ticket retry passed.")


if __name__ == "__main__":
    run()
