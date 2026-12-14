"""Check the Windows Send and Q-Split fee UI against the real wallet on private Devnet.

Set QBQ_STUDIO_DATA to the funded Studio test fixture's parent (contains
devnet/) and QUBIQOIN_WALLET_TEST_BIN_DIR to the QA binaries. Run with
python -B fee_ui.py and Playwright Chromium. Only a temporary copy is used.
The loopback Light proxy controls the mempool view, never wallet responses.
Browser reviews are discarded. The separate API check submits stale reviews
for rejection before signing. This proxy blocks all transaction broadcasts.
"""
from contextlib import ExitStack
import os
import re
import tempfile
import time
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright
from express import studio_wallet, target
from walletctl import ApiError


def qbq(amount):
    return f"{amount // 100_000_000}.{amount % 100_000_000:08d}"


def pool_report(scene):
    """Only the public node response changes. No transactions enter the node."""
    if scene == "unavailable":
        return None
    count = {"empty": 0, "quiet": 1, "busy": 120, "unreliable": 120, "partial": 501}[scene]
    stamp = int(time.time())
    rows = [dict(txid=f"{i + 1:064x}", fee=41000, size=41000, fee_per_kb=1000, depth=1, added=stamp)
            for i in range(min(count, 500))]
    if scene == "unreliable":
        rows[0]["depth"] = 2
    return {"count": count, "bytes": count * 41000, "txs": rows}


def unchanged(state):
    assert state["plan"] is None and not state["signing"]["outcome"]
    wallet = state["wallet"]
    return wallet["balance"], sorted((c["outpoint"], c["value"], c["spendable"]) for c in wallet["coins"])


def rejected_rates(wallet, wid, set_scene):
    """Even a stale or manually modified browser must not pay extra."""
    baseline = unchanged(wallet.state())
    split = [{"address": target(i), "amount": "0.01"} for i in (2, 3)]
    for path, fields in (("plan", {"recipient": target(2), "amount": "0.01"}),
                         ("split", {"wallet": wid, "recipients": split})):
        url = "/api/send/" + path
        set_scene("empty")
        for rate in (999, 1001, 10001):
            try:
                wallet.call(url, dict(fields, fee_rate=rate, express=False))
                raise AssertionError("Unquoted rate was accepted")
            except ApiError as exc:
                assert exc.status == 400 and "rate" in str(exc).lower()
            assert unchanged(wallet.state()) == baseline
        set_scene("busy")
        plan = wallet.call(url, dict(fields, fee_rate=1001, express=True))
        assert plan["express"] and plan["fee_estimate"]["blocks"] == 1
        set_scene("empty")
        wallet.call("/api/send/execute", {"id": plan["id"], "acknowledged": True})
        state, _ = wallet.wait("stale priority", lambda s: s["signing"]["outcome"], 15)
        signing = state["signing"]
        assert signing["done"] == 0 and signing["outcome"]["result"] == "failed"
        assert "priority" in signing["outcome"]["message"].lower()
        wallet.call("/api/send/discard", {})
        assert unchanged(wallet.state()) == baseline
    print("Send and Split rejected unquoted rates and stale execution before signing.", flush=True)


def run():
    with tempfile.TemporaryDirectory(prefix="qbq-fees-") as root, sync_playwright() as pw, ExitStack() as stack:
        scene = "empty"
        port = int(os.environ.get("QBQ_FEES_PORT", 42954))
        wallet, wid, initial = studio_wallet(root, stack, "light", port, set(), lambda: pool_report(scene))
        baseline = unchanged(initial)
        assert initial["app"]["devnet"] and initial["chain"]["mode"] == "light"

        def set_scene(case):
            nonlocal scene
            scene = case

        rejected_rates(wallet, wid, set_scene)
        browser = pw.chromium.launch()
        stack.callback(browser.close)
        page = browser.new_page(viewport={"width": 1400, "height": 960}, reduced_motion="reduce")
        page.set_default_timeout(12000)
        errors, attempts = [], []
        page.on("pageerror", lambda e: errors.append(str(e)))
        expired = False

        def guard(route):
            nonlocal scene
            path = urlsplit(route.request.url).path
            if path not in {"/api/send/options", "/api/send/check", "/api/send/plan",
                            "/api/send/split", "/api/send/discard"}:
                errors.append("Unexpected browser request to " + path)
                route.abort()
                return
            if path in ("/api/send/plan", "/api/send/split"):
                attempts.append(route.request.post_data_json)
                # Change the node's report after the click but before the real
                # server checks the rate. Never forge the plan or response.
                if expired:
                    scene = "empty"
            route.continue_()

        page.route("**/api/send/**", guard)
        original_limit = wallet.call("/api/send/options")["fee_ceiling"]

        def options():
            return wallet.call(f"/api/send/options?rate=0&size={size}")

        def open_form(case, limited=False):
            nonlocal scene
            scene = case
            # A fresh page prevents transient choices in one case from
            # becoming the defaults of the next one.
            if page.url == "about:blank":
                page.goto(wallet.page_url)
            else:
                page.reload()
            page.locator(f'[data-tab="{tab}"]').click()
            expect(page.locator("#view-" + tab)).to_be_visible()
            if case == "empty":
                expect(out).to_contain_text(qbq(size) + " QBQ")
                expect(totals).to_be_empty()
                expect(priority).to_be_disabled()
            if tab == "send":
                page.fill("#sendTo", target(2))
                page.fill("#sendAmt", "0.01")
            else:
                for i in range(2):
                    form.get_by_label("Recipient", exact=True).nth(i).fill(target(i + 2))
                    form.get_by_label("Amount", exact=True).nth(i).fill("0.01")
            data = options()
            assert data["estimate_size"] == size and data["min_relay"] == 1000
            if limited:
                assert data["ceiling_limited"] and not data["steps"]
                expect(page.locator("#" + prefix + "Note")).to_contain_text(re.compile("limit|ceiling", re.I))
                before = len(attempts)
                page.click(review_id)
                expect(page.locator("#toast")).to_contain_text(re.compile("limit|ceiling", re.I))
                assert len(attempts) == before and unchanged(wallet.state()) == baseline
                return data
            expect(out).to_contain_text(qbq(size) + " QBQ")
            assert not data["ceiling_limited"] and data["rates"]["normal"] == 1000
            assert data["steps"][0]["fee"] == size
            expect(standard).to_contain_text("Minimum")
            expect(standard).to_have_attribute("aria-pressed", "true")
            assert not re.search(r"about 1 min\b|1 coin,|ceiling.{0,32}\b1\.00 QBQ|Q-Express",
                                 form.inner_text(), re.I), case
            assert unchanged(wallet.state()) == baseline
            return data

        def no_priority(data):
            assert data["rates"]["express"] is None
            expect(priority).to_be_disabled()
            assert not slider.is_visible() or slider.is_disabled()

        def review(rate, blocks):
            # The amount going out and the returned change must be distinct
            # both before clicking Review and in the real transaction plan.
            preview = totals.inner_text()
            with page.expect_response(lambda r: r.url.endswith(endpoint)) as reply:
                page.click(review_id)
            assert reply.value.ok
            submitted = attempts[-1]
            assert submitted["fee_rate"] == rate and bool(submitted.get("express")) == (rate > 1000)
            expect(page.locator("#signBtn")).to_be_visible()
            plan = wallet.state()["plan"]
            fee = (rate * size + 999) // 1000
            assert plan["fee"] == fee and plan["fee_rate"] == rate and plan["size"] == size
            assert plan["inputs"] == 1 and plan["express"] == (rate > 1000)
            estimate = plan["fee_estimate"]
            assert estimate["blocks"] == blocks and estimate["pool_state"] == "complete"
            assert estimate["fee"] == fee and estimate["size"] == size and estimate["rate"] == rate
            assert estimate["extra_fee"] == 0
            assert plan["detail"]["total"] == amount + fee
            assert plan["change"] == plan["input_list"][0]["value"] - amount - fee > 0
            assert qbq(amount + fee) + " QBQ" in preview and qbq(plan["change"]) + " QBQ" in preview
            modal = page.locator("#modal")
            for value in (fee, amount + fee, plan["change"]):
                expect(modal).to_contain_text(qbq(value) + " QBQ")
            assert not re.search(r"about 1 min\b|\b1 coin\b|Q-Express", modal.inner_text(), re.I)
            modal.get_by_role("button", name="Discard", exact=True).click()
            expect(modal).to_be_hidden()
            assert unchanged(wallet.state()) == baseline

        for tab, prefix, size, amount in (("send", "fee", 37244, 1000000), ("split", "split", 37285, 2000000)):
            endpoint = "/api/send/plan" if tab == "send" else "/api/send/split"
            review_id = "#reviewBtn" if tab == "send" else "#splitReview"
            form = page.locator("#view-" + tab)
            totals = form.locator(".feectl-totals")
            extra = form.locator(".feectl-extra")
            out, eta, standard, priority, slider = (
                page.locator("#" + prefix + suffix) for suffix in ("Out", "EtaHead", "Standard", "Express", "Range")
            )
            data = open_form("empty")
            assert data["pool_state"] == "complete" and data["pool"]["count"] == 0
            no_priority(data)
            expect(eta).to_contain_text("Next block possible")
            expect(page.locator("#" + prefix + "Note")).to_contain_text(re.compile("empty", re.I))
            if tab == "split":
                expect(page.locator("#splitRate")).not_to_be_editable()
            else:
                # One very small payment pays the same byte fee as a larger
                # payment with the same shape. Make the impact unmistakable.
                page.fill("#sendAmt", "0.0004")
                expect(out).to_contain_text("0.00037244 QBQ")
                expect(totals).to_contain_text("0.00077244 QBQ")
                expect(form.locator(".feectl-share.high")).to_contain_text("93.11%")
                # A payment with no change uses one fewer 41-byte output.
                # Going back must restore the exact estimate for two outputs.
                value = max(c["value"] for c in initial["wallet"]["coins"] if c["spendable"])
                page.fill("#sendAmt", qbq(value - 37203))
                expect(out).to_contain_text("0.00037203 QBQ")
                expect(totals).not_to_contain_text("Change")
                # A 500-qubit remainder cannot fund change. The actual
                # fee includes it and the old confirmation estimate expires.
                page.fill("#sendAmt", qbq(value - 37203 - 500))
                expect(out).to_contain_text("0.00037703 QBQ")
                expect(extra).to_contain_text("0.000005 QBQ")
                expect(eta).not_to_contain_text("Next block possible")
                page.fill("#sendAmt", "0.01")
                expect(out).to_contain_text("0.00037244 QBQ")
                expect(eta).to_contain_text("Next block possible")
            review(1000, 1)
            print(tab, "empty pool, one input with change, fee", qbq(size), "QBQ", flush=True)
            no_priority(open_form("quiet"))

            for case in ("unavailable", "partial", "unreliable"):
                data = open_form(case)
                assert data["pool_state"] == case
                no_priority(data)
                assert all(data["steps"][0][key] is None for key in ("blocks", "secs", "bytes_ahead"))
                expect(eta).not_to_contain_text("Next block possible")
                assert not re.search(r"\b\d+\s*(?:min|block)", eta.inner_text(), re.I)
            print(tab, "unknown, partial and unreliable pools have no premium or countdown", flush=True)

            try:
                wallet.call("/api/send/fee-ceiling", {"ceiling": qbq(size)})
                data = open_form("busy")
                assert data["fee_ceiling"] == size and len(data["steps"]) == 1
                no_priority(data)
                wallet.call("/api/send/fee-ceiling", {"ceiling": qbq(size - 1)})
                no_priority(open_form("busy", limited=True))
            finally:
                wallet.call("/api/send/fee-ceiling", {"ceiling": qbq(original_limit)})

            busy = open_form("busy")
            assert busy["rates"]["express"] == 1001 and busy["steps"][0]["blocks"] == 2
            expect(priority).to_be_enabled()
            expect(priority).to_contain_text("Priority")
            expect(eta).to_contain_text("2 blocks")
            expect(slider).to_be_enabled()
            slider.press("End")
            expect(eta).to_contain_text("Next block possible")
            expect(extra).to_contain_text("0.00000038 QBQ")
            standard.click()
            expect(eta).to_contain_text("2 blocks")
            expect(out).to_contain_text(qbq(size) + " QBQ")
            # An amount the fixture cannot fund must drop an existing
            # premium. Returning to a valid amount must not reselect it.
            field = (page.locator("#sendAmt") if tab == "send" else
                     form.get_by_label("Amount", exact=True).first)
            priority.click()
            field.fill(qbq(baseline[0]["spendable"] + 1))
            expect(priority).to_be_disabled()
            expect(standard).to_have_attribute("aria-pressed", "true")
            expect(totals).to_be_empty()
            field.fill("0.01")
            expect(priority).to_be_enabled()
            expect(standard).to_have_attribute("aria-pressed", "true")
            priority.click()
            expect(out).to_contain_text(qbq((size * 1001 + 999) // 1000) + " QBQ")
            expect(eta).to_contain_text("Next block possible")
            review(1001, 1)
            open_form("busy")
            priority.click()
            expect(priority).to_have_attribute("aria-pressed", "true")
            expired = True
            with page.expect_response(lambda r: r.url.endswith(endpoint)) as rejected:
                page.click(review_id)
            expired = False
            assert rejected.value.status == 400 and "priority" in rejected.value.text().lower()
            expect(page.locator("#modal")).to_be_hidden()
            assert unchanged(wallet.state()) == baseline
            print(tab, "ceiling respected, congestion improves 2 blocks to 1, stale premium rejected", flush=True)

        assert not errors, errors
        assert len(attempts) == 6 and unchanged(wallet.state()) == baseline
        print("Fee checks passed without signing, broadcasting or changing wallet funds.")


if __name__ == "__main__":
    run()
