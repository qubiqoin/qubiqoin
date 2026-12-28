"""Desktop lock dialogs with an offline browser fixture. No node, funds or signing.

Run with python apps/qubiqoin-wallet/tests/funding.py and Playwright Chromium.
"""
from pathlib import Path
import re

from playwright.sync_api import expect, sync_playwright


ROOT = Path(__file__).resolve().parents[3]
UI = ROOT / "apps/qubiqoin-wallet/ui"
ASSETS = ROOT / "design/assets"
ORIGIN = "https://wallet.invalid"


FIXTURE = """
import { fundingPanel } from '/ui/funding.mjs';
window.calls = [];
window.active = true;
const draft = {btc_sats:50000,qbq_qubits:500000000000,ttl:2592000};
const txid = '1'.repeat(64), refund = '2'.repeat(64), token = '3'.repeat(64);
const owner = '5'.repeat(64);
const kit = "abcdef", now = Math.floor(Date.now()/1000);
const job = {txid,side:"buy",unlock:now+31*86400,amount:draft.btc_sats,net:49800,
  deadline:now+86400,confirmations:null,refund,auto_list:true,quote:null,receipt:false,
  return_sent:false,return_depth:null,warning:"Check the deposit before retrying."};
const api = async (url, body) => {
  if (body.wallet !== "wallet-id" || url !== "/api/market/funding") throw new Error("Unexpected request");
  const sell = body.side === "sell", amount = sell ? body.qbq_qubits : body.btc_sats;
  calls.push({...body,password:body.password?'[present]':undefined});
  switch(body.op) {
    case "review":
      return {token,terms:{...body,txid,vout:0,unlock:now+(sell?50:31)*86400,created:now,
        expires:now+draft.ttl,owner:(sell?"":"02")+owner},
        plan:{address:"example-lock",fee:250,refund_fee:200,refund_amount:amount-(window.badFee?199:200),
          destination:"example-return",descriptor:sell?"example-descriptor":undefined}};
    case "lock":
      if (body.txid!==txid || body.token!==token || body.confirmed!==true || body.password!=="fixture only")
        throw new Error("Incorrect approval.");
      if (window.simulateBackupFailure) throw Object.assign(new Error("Backup error"),{status:400,data:{error:"Cannot save the signed return."}});
      if (window.dropResponse) throw new Error("No response");
      return {accepted:true,backup_saved:true,txid,refund};
    case "export": return {kit};
    case "restore": return {ok:true,txid};
    case "stop": job.auto_list = false; return {ok:true};
    case "discard": return {ok:true};
    default: throw new Error("Unexpected operation");
  }
};
const c = {h,api,icon,button,field,hashbox,notice,openModal,closeModal,confirmModal,duration,fail};
const panel = fundingPanel(c,"wallet-id",()=>active,async()=>panel.update([job]));
panel.update([]);
document.getElementById('market-archive').append(panel.root);
window.start = side => { panel.fund({...draft,side}); };
"""


def install(page, errors):
    # Load the real helper functions, dialog and styles without starting the
    # wallet's state polling, API client, backup wizard or platform integrations.
    index = (UI / "index.html").read_text("utf-8")
    app = (UI / "app.js").read_text("utf-8")
    helpers = (app[app.index("const $ ="):app.index("export async function api")] +
               app[app.index("let toastTimer"):app.index("export let S =")])
    modal = index[index.index('<div id="modal"'):index.index('<div id="cmdk"')]
    styles = re.findall(r'<link rel="stylesheet" href="([^"]+)">', index)
    links = "".join(f'<link rel="stylesheet" href="{name}">' for name in styles)
    html = ('<!doctype html><html data-theme="dark"><head>' + links + '</head><body>' +
            '<div id="market-archive"></div>' + modal + '<script type="module">' +
            helpers + FIXTURE + '</script></body></html>')
    files = {ORIGIN + "/ui/funding.mjs": UI / "funding.mjs",
             ORIGIN + "/ui/market-model.mjs": ROOT / "integrations/chrome/market.mjs"}
    for path in styles:
        name = path.split("/", 2)[2]
        folder = ASSETS if path.startswith("/assets/") else UI if (UI / name).exists() else ROOT / "website/shared"
        files[ORIGIN + path] = folder / name
    for font in (ASSETS / "fonts").glob("*.woff2"):
        files[ORIGIN + "/assets/fonts/" + font.name] = font

    def offline(route):
        url = route.request.url
        if url == ORIGIN + "/":
            return route.fulfill(content_type="text/html;charset=utf-8", body=html)
        if url in files:
            return route.fulfill(path=files[url])
        errors.append(url)
        return route.abort()

    page.on("pageerror", lambda error: errors.append(str(error)))
    page.route("**/*", offline)
    page.goto(ORIGIN)
    page.wait_for_function("window.start !== undefined")


def check(page):
    errors = []
    install(page, errors)

    def button(text):
        return page.get_by_role("button", name=text, exact=True)

    def download(text):
        with page.expect_download() as downloaded:
            button(text).click()
        assert downloaded.value.suggested_filename == "QBQ-" + "1"*64 + ".qbqlock"
        assert downloaded.value.path().read_bytes() == b"abcdef"

    modal = page.locator("#modalBody")
    title = page.locator("#modalTitle")
    password = modal.locator("input[type=password]")
    box = modal.get_by_role("checkbox")
    panel = page.locator("#market-archive")
    for side in ["buy", "sell"]:
        page.evaluate("side=>start(side)", side)
        expect(title).to_contain_text("Review ")
        assert page.evaluate("calls.at(-1).op") == "review"
        expect(box).to_have_count(0)
        expect(modal).to_contain_text("No trade settlement")
        expect(modal).to_contain_text("Earliest return")
        expect(password).to_be_visible()
        assert page.evaluate("document.querySelector('#modalBody').scrollWidth <= document.querySelector('#modalBody').clientWidth")
        if side == "sell":
            modal.locator("summary").click()
            expect(modal).to_contain_text("example-descriptor")
            modal.locator("summary").click()
        else:
            for amount in ["0.00050000", "0.00000250", "0.00000200", "0.00049800", "0.00050250"]:
                expect(modal).to_contain_text(amount + " BTC")
        final = button("Lock 0.00050000 BTC" if side=="buy" else "Lock 5000.00000000 QBQ")
        final.click()
        assert page.evaluate("calls.at(-1).op") == "review"
        password.fill("fixture only")
        final.evaluate("(b)=>{b.click(); b.click()}")
        expect(panel).to_contain_text("Deposit submitted")
        expect(panel).to_contain_text("Encrypted return saved locally")
        expect(password).to_have_count(0)
        assert page.evaluate("calls.slice(-2).map(x=>x.op)") == ["review","lock"]
        assert page.evaluate("calls.at(-1).token") == "3"*64
        assert page.evaluate("calls.at(-1).password") == "[present]"
        if side == "sell":
            break
        button("Stop auto-list").click()
        button("Stop listing").click()
        expect(panel).to_contain_text("Return only")
        assert page.evaluate("calls.at(-1).op") == "stop"
        button("Restore return file").click()
        modal.locator('input[type=file]').set_input_files(
            {"name": "test.qbqlock", "mimeType": "text/plain", "buffer": b"abcdef"})
        button("Restore return").click()
        expect(panel).to_contain_text("Return restored")
        assert page.evaluate("calls.at(-1).op") == "restore"
        download("Save another copy")
    for mode, message in [("simulateBackupFailure","Cannot save the signed return."),("dropResponse","Deposit status unknown")]:
        page.evaluate("mode=>{window[mode]=true;start('buy')}",mode)
        password.fill("fixture only")
        button("Lock 0.00050000 BTC").click()
        expect(panel).to_contain_text(message)
        page.evaluate("mode=>{window[mode]=false}",mode)

    page.evaluate('start("sell")')
    expect(title).to_have_text("Review QBQ lock")
    button("Cancel").click()
    assert page.evaluate("calls.at(-1).token") == "3"*64
    page.evaluate('window.badFee = true; start("sell")')
    expect(page.locator("#toast")).to_contain_text("fees changed")
    assert page.evaluate("calls.at(-1).op") == "discard"
    assert page.evaluate("calls.filter(c=>c.op==='lock').length") == 4
    assert page.evaluate("calls.filter(c=>['sign','fund'].includes(c.op)).length") == 0
    assert not errors, errors
    print("Desktop review, backup, uncertain deposit, restoration and cancellation tests passed.")


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel='chrome')
        try:
            for width in [1140, 390]:
                check(browser.new_page(viewport={"width": width, "height": 850}, service_workers="block"))
        finally:
            browser.close()
