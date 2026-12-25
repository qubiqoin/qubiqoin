"""Developer Center browser checks with a disposable, unfunded Devnet wallet.

Run against QUBIQOIN_WALLET_TEST_BIN_DIR. Use --source-ui during development
to load the Studio and Developer Center files from this checkout in the test browser.
"""
from contextlib import ExitStack
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import expect, sync_playwright
from browser import edge_path
from walletctl import Wallet, PASSWORD_A


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-dev-center-") as temp, ExitStack() as stack:
        wallet = Wallet(temp, dna_api=42897, dna_p2p=42896)
        stack.callback(wallet.quit)
        wallet.wait("local DNA", lambda s: s["chain"]["stage"] == "ready", 90)
        owner = wallet.call("/api/wallets/create", {"name": "Developer QA", "password": PASSWORD_A})["id"]
        pw = stack.enter_context(sync_playwright())
        browser = pw.chromium.launch(executable_path=edge_path())
        stack.callback(browser.close)
        page = browser.new_page(viewport={"width": 1440, "height": 950}, reduced_motion="reduce")
        page.set_default_timeout(10000)
        errors, opens = [], []
        page.on("pageerror", lambda e: errors.append(str(e)))
        # Keep the workstation clipboard untouched, including during read-back.
        page.add_init_script("""Object.defineProperty(navigator,'clipboard',{value:{
          writeText:async text=>{window.testCopy=text}, readText:async()=>window.testCopy
        }})""")
        if "--source-ui" in sys.argv:
            ui = Path(__file__).resolve().parents[1] / "ui"
            page.route("**/ui/studio.js", lambda route: route.fulfill(path=ui / "studio.js"))
            page.route("**/ui/studio.css", lambda route: route.fulfill(path=ui / "studio.css"))
            page.route("**/ui/dash.css", lambda route: route.fulfill(path=ui / "dash.css"))

        def open_link(route):
            opens.append(route.request.post_data_json["target"])
            route.fulfill(json={"ok": True})

        page.route("**/api/open", open_link)
        page.goto(wallet.page_url)
        if not wallet.state()["settings"]["first_run_done"]:
            prompt = page.get_by_role("dialog", name="Your DNA")
            prompt.get_by_role("checkbox").first.uncheck()
            prompt.get_by_role("button", name="Continue").click()
        tab = page.locator('[data-tab="developers"]')
        tab.click()
        view = page.locator("#view-developers")
        expect(view).to_be_visible()
        expect(view.locator(".dev-env")).to_contain_text("Devnet")
        expect(view.locator(".dev-env")).to_contain_text("Full DNA")
        rows = view.locator("article:visible")
        search = view.get_by_role("searchbox")
        commands = {
            "getblockchaininfo": "verification",
            "getwalletinfo": "available",
            "listtransactions 5": "[]",
            "help resolve": "resolve",
            "getmininginfo": "phase",
            "getmarketinfo": "orders",
            "getchangeinfo": "eligible_change",
            "listpending 5": "[]",
            "toqubits 1.25": "125000000 qubits",
        }
        expect(rows).to_have_count(len(commands))
        assert rows.locator("code").all_text_contents() == list(commands)
        assert not opens
        for width in (1440, 1024, 430, 360):
            page.set_viewport_size({"width": width, "height": 950})
            for category, count in [("Node API", 6), ("Guides", 7), ("Console", len(commands))]:
                view.get_by_role("button", name=category, exact=True).click()
                expect(rows).to_have_count(count)
                assert page.locator("#page").evaluate("p=>p.scrollWidth<=p.clientWidth+1"), (width, category)

        page.set_viewport_size({"width": 1440, "height": 950})
        search.fill("<img src=x onerror=alert()>")
        expect(rows).to_have_count(0)
        expect(view.locator("img")).to_have_count(0)
        view.get_by_role("button", name="Clear search").click()
        expect(search).to_be_focused()
        search.fill("voucher")
        expect(rows).to_have_count(1)
        for text in ("Payment speed", "Standard QBQ", "Priority", "minimum", "fee",
                     "Test only", "cannot be transferred", "confirmation before the refund deadline"):
            expect(rows).to_contain_text(text)
        search.fill("MEMPOOL")
        expect(rows).to_have_count(1)
        rows.get_by_role("button", name="Copy path").click()
        assert page.evaluate("window.testCopy") == "/v1/mempool"
        assert not opens
        rows.get_by_role("button", name="API guides").click()
        expect(rows.get_by_role("button", name="API guides")).to_be_enabled()
        assert opens == ["developers"]
        console = page.locator("#terminal")
        log = page.locator(".term-out")
        initial_log = log.text_content()
        for command, result in commands.items():
            search.fill(command)
            expect(rows).to_have_count(1)
            rows.get_by_role("button", name="Copy", exact=True).click()
            assert page.evaluate("window.testCopy") == command
            before = log.text_content()
            rows.get_by_role("button", name="Prepare in Console").click()
            expect(console).to_be_focused()
            expect(console).to_have_value(command)
            assert log.text_content() == before
            console.press("Enter")
            expect(log.locator("pre").last).to_contain_text(result)
            expect(log.locator(".term-error")).to_have_count(0)
            tab.click()
        page.locator('[data-tab="console"]').click()
        catalog = page.locator(".cmd-catalog")
        choices = catalog.locator(".cmd-row")
        all_count = choices.count()
        assert all_count >= len(commands)
        category = page.get_by_role("combobox", name="Command category")
        find = page.get_by_role("searchbox", name="Find a command")
        category.select_option("Payments")
        assert 0 < choices.count() < all_count
        find.fill("GETBLOCKCOUNT")
        expect(choices).to_have_count(0)
        category.select_option("Network")
        expect(choices).to_have_count(1)
        before = log.text_content()
        choices.first.click()
        expect(console).to_have_value("getblockcount")
        assert log.text_content() == before
        for width in (1440, 1024, 961, 860, 430, 360):
            page.set_viewport_size({"width": width, "height": 950})
            assert page.locator("#page").evaluate("p=>p.scrollWidth<=p.clientWidth+1"), ("Console", width)
            assert catalog.evaluate("p=>p.scrollWidth<=p.clientWidth+1"), ("Catalog", width)
        page.set_viewport_size({"width": 1440, "height": 950})
        for invalid in ["unknown secret-marker", "help missingcommand", "gettransaction bad-id",
                        "listtransactions 51", "verifyrequest invalid", "toqubits 1.000000001", "__proto__"]:
            count = log.locator("pre").count()
            console.fill(invalid)
            console.press("Enter")
            expect(log.locator("pre")).to_have_count(count + 1)
            expect(log.locator("pre").last).to_contain_text("Input discarded")
            # A sibling timestamp can complete a prefix (e.g. '5' and '13:00').
            assert all(invalid not in entry for entry in log.locator("summary code,pre").all_text_contents())
            expect(console).to_have_value("")
        console.press("ArrowUp")
        expect(console).to_have_value("toqubits 1.25")
        console.fill("help")
        tab.click()
        rows.get_by_role("button", name="Prepare in Console").click()
        expect(console).to_have_value("help")
        header = page.locator("#headerStats")
        balance = header.locator("#headerBalance")
        expect(header).to_be_visible()
        expect(balance).to_contain_text("QBQ")
        header.locator("#headerFunds").click()
        expect(balance).to_have_text("•••• QBQ")
        header.locator("#headerFunds").click()
        expect(balance).not_to_contain_text("••••")
        wallet.call("/api/lock", {})
        expect(page.locator("#unlockPw")).to_be_visible()
        expect(header).to_be_hidden()
        expect(balance).to_be_empty()
        expect(view.locator('input[type="search"]')).to_have_value("")
        assert log.text_content() == initial_log
        expect(console).to_have_value("")
        expect(page.locator(".cmd-search input")).to_have_value("")
        expect(page.locator(".cmd-search select")).to_have_value("All")
        expect(choices).to_have_count(all_count)
        wallet.call("/api/unlock", {"id": owner, "password": PASSWORD_A})
        expect(console).to_be_visible(timeout=30000)
        console.press("ArrowUp")
        expect(console).to_have_value("")
        assert log.text_content() == initial_log
        expect(page.get_by_role("button", name="Copy result")).to_be_disabled()
        expect(balance).to_contain_text("QBQ")
        console.fill("getblocktim")
        console.press("Tab")
        expect(console).to_have_value("getblocktiming")
        console.press("Enter")
        expect(log.locator("pre")).to_have_count(1)
        console.fill("draft")
        console.press("ArrowUp")
        expect(console).to_have_value("getblocktiming")
        console.press("ArrowDown")
        expect(console).to_have_value("draft")
        console.press("Escape")
        expect(console).to_have_value("")
        page.locator(".cmd-tabs button").last.click()
        expect(choices).to_have_count(1)
        choices.first.click()
        expect(console).to_have_value("getblocktiming")
        expect(log.locator("pre")).to_have_count(1)
        console.press("Control+l")
        expect(log.locator("pre")).to_have_count(0)
        console.press("ArrowUp")
        expect(console).to_have_value("")
        assert not errors, errors
        print("Developer Center layout, search, copy, external link, Console review and lock checks passed.")


if __name__ == "__main__":
    run()
