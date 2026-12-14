"""Live desktop receipts using disposable copies of the funded Devnet fixture.

The two receivers watch the same wallet on different installations. One
runs a node and one reads its loopback API. Neither page reloads. A third
wallet signs a payment with two outputs to the receiver and one to itself.
Set QBQ_RECEIPT_SINGLE=1 to send 5 QBQ to a single recipient instead.
Set QBQ_RECEIPT_TIMING=1 for an independent websocket-client timestamp.
"""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import shutil
import tempfile
import time

from playwright.sync_api import expect, sync_playwright
from walletctl import Wallet, WORK, PASSWORD_A, PASSWORD_B


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-receipts-") as root, sync_playwright() as pw, ExitStack() as stack:
        source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e")) / "devnet"
        port = int(os.environ.get("QBQ_RECEIPTS_PORT", 42891))

        def start(name, offset, sender=False):
            data = Path(root) / name
            network = data / "devnet"
            shutil.copytree(source, network, ignore=shutil.ignore_patterns("dna") if offset else None)
            settings = network / "settings.json"
            config = json.loads(settings.read_text())
            config.update(auto_update=False, update_check_minutes=0, allow_inbound=False, upnp=False,
                          manual_peers=[], first_run_done=True, dna_mode="light" if offset else "full",
                          mining={"resume": False, "was_running": False}, sounds=False,
                          light_nodes=[f"http://127.0.0.1:{port}"] if offset else [])
            settings.write_text(json.dumps(config))
            wallet = Wallet(str(data), network="devnet", dna_api=port + offset, dna_p2p=port + offset - 1)
            stack.callback(wallet.quit)
            state, _ = wallet.wait(name + " connects", lambda s: s["chain"]["stage"] == "ready", 90)
            assert state["app"]["devnet"] and state["chain"]["mode"] == config["dna_mode"]
            account = "Main wallet" if sender else "Second wallet"
            wid = next(x["id"] for x in state["wallets"] if x["name"] == account)
            wallet.call("/api/unlock", {"id": wid, "password": PASSWORD_A if sender else PASSWORD_B})
            wallet.wait(name + " catches up", lambda s: s["chain"]["height"] == s["wallet"]["height"], 90)
            return wallet

        full = start("full", 0)
        light = start("light", 2)
        payer = start("payer", 4, sender=True)
        browser = pw.chromium.launch()
        stack.callback(browser.close)
        errors, receivers = [], []
        single = os.environ.get("QBQ_RECEIPT_SINGLE") == "1"
        amount = "5.00" if single else "0.03000001"
        for wallet in (full, light):
            page = browser.new_page(viewport={"width": 1320, "height": 900})
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("console", lambda msg: errors.append(msg.text) if msg.type == "error" and "Failed to load resource" not in msg.text else None)
            page.goto(wallet.page_url)
            if wallet is light:
                page.locator('[data-tab="qalert"]').click()
                page.uncheck("#qalert0")
                page.locator('[data-tab="overview"]').click()
            expect(page.locator("#ovPending")).to_be_hidden()
            page.locator('[data-tab="receive"]').click()
            expect(page.locator("#recvWatch")).to_contain_text("Live detection on", timeout=20000)
            expect(page.locator("#recvPending")).to_be_hidden()
            page.locator('[data-tab="overview"]').click()
            page.evaluate("""expected => {
                const banner = document.getElementById("ovPending");
                new MutationObserver(() => {
                    if (!banner.hidden && banner.textContent.includes(expected) && !window.receiptAt)
                        window.receiptAt = Date.now();
                }).observe(banner, {childList:true,attributes:true,subtree:true});
            }""", amount + " QBQ")
            icons = ("qpay", "qverify", "qalert", "split", "vault", "inheritance", "escrow")
            for tab in icons:
                icon = page.locator(f'#rail [data-tab="{tab}"] svg')
                expect(icon.locator("use")).to_have_attribute("href", "#i-" + (tab if tab.startswith("q") else "q" + tab))
                box = icon.evaluate("el => [el.getBBox().width, el.getBBox().height, el.clientWidth]")
                assert box[2] > 0 and min(box[:2]) >= box[2] * 0.5, (tab, box)
            if wallet is full:
                page.locator('[data-tab="send"]').click()
                page.locator("#sendSplit").click()
                expect(page.locator("#view-split")).to_be_visible()
                page.locator('[data-tab="overview"]').click()
            receivers.append((wallet, page, page.locator("#ovAvail").inner_text()))
        # A relay can miss a payment entirely before a block arrives. This
        # client must still show the verified receipt even with no hint.
        missed = browser.new_page(viewport={"width": 1050, "height": 850})
        missed.on("pageerror", lambda e: errors.append(str(e)))
        active = light.state()["active"]
        missed.route("**/api/payments/incoming", lambda route: route.fulfill(
            json={"wallet": active, "outputs": [], "complete": True}))
        missed.goto(light.page_url)
        expect(missed.locator("#ovPending")).to_be_hidden()
        receive = full.state()["wallet"]["receive"]
        address = receive["current"]
        second = next(a["address"] for a in receive["addresses"] if a["address"] != address)
        assert {address, second} <= {a["address"] for a in light.state()["wallet"]["receive"]["addresses"]}
        payer_address = payer.state()["wallet"]["receive"]["current"]
        rate = payer.call("/api/send/options")["rates"]["normal"]
        if single:
            plan = payer.call("/api/send/plan", {"recipient": address, "amount": "5", "fee_rate": rate})
        else:
            plan = payer.call("/api/send/split", {
                "wallet": payer.state()["active"],
                "recipients": [{"address": address, "amount": "0.01000001"},
                               {"address": second, "amount": "0.02"},
                               {"address": payer_address, "amount": "0.03"}],
                "fee_rate": rate,
            })
        print("Signing private Devnet payment", flush=True)
        # Optional independent timestamp at the node. This observer only
        # listens and never supplies data to either wallet.
        observed = {}
        if os.environ.get("QBQ_RECEIPT_TIMING"):
            import threading
            import websocket
            ws = websocket.create_connection(f"ws://127.0.0.1:{port}/v1/ws", timeout=60, suppress_origin=True)
            stack.callback(ws.close)
            assert json.loads(ws.recv())["type"] == "info"

            def record():
                while True:
                    event = json.loads(ws.recv())
                    if event.get("type") == "tx":
                        observed[event["txid"]] = time.time_ns() // 1_000_000
                        return

            observer = threading.Thread(target=record, daemon=True)
            observer.start()
        started_ms = time.time_ns() // 1_000_000
        payer.call("/api/send/execute", {"id": plan["id"], "acknowledged": True})
        signed, _ = payer.wait("signing", lambda s: s["signing"]["outcome"], 600, every=0.15)
        sent_ms = time.time_ns() // 1_000_000
        outcome = signed["signing"]["outcome"]
        assert outcome["result"] == "sent", outcome.get("message")
        txid = outcome["txid"]
        if os.environ.get("QBQ_RECEIPT_TIMING"):
            observer.join(5)
            assert txid in observed
            print(f"Node event from signing request: {observed[txid]-started_ms} ms", flush=True)
        selector = f'tr[data-txid="{txid}"]'
        assert not any(o["id"] == txid for o in payer.call("/api/payments/incoming")["outputs"])
        for wallet, page, available in receivers:
            expect(page.locator("#ovPending")).to_contain_text(amount + " QBQ", timeout=12000)
            expect(page.locator("#ovPending")).to_contain_text("Not spendable")
            expect(page.locator("#ovAvail")).to_have_text(available)
            expect(page.locator("#ovRecent " + selector)).to_have_attribute("data-state", "pending")
            ms = int(page.evaluate("window.receiptAt")) - started_ms
            print(f"{'Full' if wallet is full else 'Light'} pending from signing request: {ms} ms", flush=True)
            if txid in observed:
                print(f"From node event to visible pending payment: {started_ms+ms-observed[txid]} ms", flush=True)
            assert 0 <= ms < 600_000
        print(f"Sender first reported broadcast at {sent_ms-started_ms} ms (150 ms polling)", flush=True)
        for wallet, page, available in receivers:
            page.set_viewport_size({"width": 390, "height": 850})
            assert page.locator("#ovPending").evaluate("el => el.scrollWidth <= el.clientWidth + 1")
            page.set_viewport_size({"width": 1320, "height": 900})
            page.locator('[data-tab="history"]').click()
            expect(page.locator("#histPending")).to_contain_text(amount + " QBQ")
            expect(page.locator("#histBody " + selector)).to_have_count(1)
            expect(page.locator("#histBody " + selector)).to_have_attribute("data-state", "pending")
            page.locator("#histBody " + selector).click()
            expect(page.locator("#qverifyResult")).to_contain_text("Pending")
            expect(page.locator("#qverifyResult")).to_contain_text(amount + " QBQ")
            page.locator('[data-tab="overview"]').click()
        receivers[1][1].locator('[data-tab="history"]').click()
        expect(missed.locator("#ovPending")).to_be_hidden()
        expect(missed.locator("#ovRecent " + selector)).to_have_count(0)
        full.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
        full.wait("confirmation", lambda s: any(r["id"] == txid and r["state"] == "confirmed"
                                                  for r in s["wallet"]["history"]), 180)
        full.call("/api/mining/stop", {})
        expect(missed.locator("#ovRecent " + selector)).to_have_attribute("data-state", "confirmed", timeout=25000)
        expect(missed.locator("#ovPending")).to_be_hidden()
        expect(missed.locator("#ovRecent " + selector)).to_contain_text(amount)
        for wallet, page, available in receivers:
            root_id = "#ovRecent" if wallet is full else "#histBody"
            expect(page.locator(root_id + " " + selector)).to_have_attribute("data-state", "confirmed", timeout=25000)
            page.locator('[data-tab="overview"]').click()
            expect(page.locator("#ovPending")).to_be_hidden()
            expect(page.locator("#ovPending")).to_be_empty()
            expect(page.locator("#ovRecent " + selector)).to_have_attribute("data-state", "confirmed")
            expect(page.locator("#ovAvail")).not_to_have_text(available)
            page.locator('[data-tab="history"]').click()
            expect(page.locator("#histBody " + selector)).to_have_count(1)
            expect(page.locator("#histBody " + selector)).to_have_attribute("data-state", "confirmed")
            expect(page.locator("#histBody " + selector)).to_contain_text(amount)
            expect(page.locator("#histPending")).to_be_hidden()
            expect(page.locator("#histPending")).to_be_empty()
            page.reload()
            page.locator('[data-tab="overview"]').click()
            expect(page.locator("#ovRecent " + selector)).to_have_attribute("data-state", "confirmed")
            expect(page.locator("#ovPending")).to_be_hidden()
            page.locator('[data-tab="history"]').click()
        expect(page.locator('#histBody [aria-label="Open in explorer"]')).to_have_count(0)
        expect(page.locator('#histBody [aria-label="Copy explorer link"]')).to_have_count(0)
        # Exercise public link controls with local test data. No browser
        # leaves the test origin or touches the system clipboard.
        links = browser.new_page(viewport={"width": 1320, "height": 900})
        links.on("pageerror", lambda e: errors.append(str(e)))
        links.add_init_script("""Object.defineProperty(navigator, 'clipboard', {value:{
          writeText: async text => {window.copied=text}, readText: async () => window.copied
        }})""")

        def public_view(route):
            response = route.fetch()
            data = response.json()
            data["app"].update(devnet=False, has_public_explorer=True)
            route.fulfill(response=response, json=data)

        # A node with no event stream must still use periodic scans.
        links.route("**/api/payments/events?*", lambda route: route.fulfill(json={"seq": 0, "live": False}))
        links.route("**/api/state", public_view)
        links.goto(light.page_url)
        links.locator('[data-tab="receive"]').click()
        expect(links.locator("#recvWatch")).to_contain_text("Automatic checks on", timeout=12000)
        expect(links.locator("#recvPending")).to_be_hidden()
        links.locator('[data-tab="history"]').click()
        row = links.locator("#histBody " + selector)
        expect(row.locator('[aria-label="Open in explorer"]')).to_be_visible()
        row.locator('[aria-label="Copy transaction ID"]').click()
        links.wait_for_function("id => window.copied === id", arg=txid, timeout=4000)
        row.locator('[aria-label="Copy explorer link"]').click()
        url = "https://qubiqoin.com/explorer/#/tx/" + txid
        links.wait_for_function("target => window.copied === target", arg=url, timeout=4000)
        links.set_viewport_size({"width": 390, "height": 850})
        assert links.locator("#histBody .table-wrap").evaluate("el => el.scrollWidth <= el.clientWidth + 1")
        assert not errors, errors
        print("Both wallets replaced the observed payment with verified history without reloading", flush=True)


if __name__ == "__main__":
    run()
