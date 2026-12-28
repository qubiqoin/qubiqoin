"""Desktop return tracking with an offline browser fixture. No node, funds or signing.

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
const txid = '1'.repeat(64), refund = '2'.repeat(64);
const kit = "abcdef", now = Math.floor(Date.now()/1000);
const job = {txid,side:"sell",unlock:now+50*86400,amount:400000000,net:399999600,
  deadline:now+86400,confirmations:19,refund,auto_list:false,quote:null,receipt:false,
  return_sent:false,return_depth:null,warning:null,owner_path:"0/1"};
window.tracked = [];
window.answer = {ok:true,restored:0,already_tracked:0,unavailable:0};
window.found = {ok:true,outputs:[]};
window.contract = {txid:"a".repeat(64),vout:2,unlock:now+86400,amount:625000000,known:false};
window.pages = [];
const api = async (url, body) => {
  const vault = ["find_vault","recover_vault"].includes(body.op);
  if (body.wallet !== "wallet-id" || url !== (vault?"/api/market/locked/submit":"/api/market/funding"))
    throw new Error("Unexpected request");
  calls.push({...body});
  switch(body.op) {
    case "find_vault":
      if (window.waitVault) await new Promise(resolve=>{window.resumeVault=resolve;});
      if (!found) throw new Error("No sync");
      return found;
    case "recover_vault":
      if (window.waitRestore) await new Promise(resolve=>{window.resumeRestore=resolve;});
      return {ok:!window.failRestore};
    case "recover_local":
      if (window.pending) await new Promise(resolve => { window.resume = resolve; });
      if (!answer) throw new Error("Test interruption");
      if (answer.ok && answer.restored === 1) tracked=[job];
      return answer;
    case "export": return {kit};
    case "restore": tracked=[job]; return {ok:true,txid};
    case "stop": job.auto_list = false; return {ok:true};
    case "recheck": job.return_depth=null; job.return_sent=false; return {ok:true};
    default: throw new Error("Unexpected operation");
  }
};
const c = {h,api,icon,button,field,hashbox,notice,openModal,closeModal,confirmModal,duration,fail,go:id=>pages.push(id)};
const panel = fundingPanel(c,"wallet-id",()=>active,async()=>panel.update(tracked));
window.showJob = changes => {
  Object.assign(job,changes);
  panel.update(tracked = [job]);
};
panel.update([]);
document.getElementById('market-archive').append(panel.root);
window.ready = true;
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
    page.wait_for_function("window.ready === true")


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
    panel = page.locator("#market-archive")
    find = button("Find my returns")
    advanced = panel.locator("summary")
    files = page.locator("input[type=file]")
    expect(find).to_be_visible()
    expect(panel).to_contain_text("Tracked deposits need no file import")
    expect(panel).to_contain_text("selected, unlocked and online")
    expect(panel).to_contain_text("Full DNA")
    expect(button("Restore return file")).to_have_count(0)
    expect(files).to_have_count(0)
    expect(page.locator("input[type=password]")).to_have_count(0)
    assert not page.evaluate("calls")
    assert panel.evaluate("p=>p.scrollWidth <= p.clientWidth + 1")

    # A missing backup is not proof that money has been returned.
    find.click()
    expect(panel).to_contain_text("No local backups found")
    expect(panel).to_contain_text("saved QBQ contracts in Vault")
    assert page.evaluate("calls") == [{"wallet":"wallet-id", "op":"recover_local"},
                                       {"wallet":"wallet-id", "op":"find_vault"}]
    expect(panel).to_contain_text("No additional QBQ contracts found")
    button("Open Vault").click()
    assert page.evaluate("pages") == ["vault"]
    expect(files).to_have_count(0)

    # Missing local copy. Finding and reviewing a contract cannot send or
    # sign a payment, and the exact terms must be confirmed before import.
    page.evaluate("found.outputs=[contract]")
    find.click()
    expect(panel).to_contain_text("No local backups found")
    expect(panel).to_contain_text("6.25000000 QBQ")
    expect(panel).to_contain_text("Missing from Vault")
    assert panel.evaluate("p=>p.scrollWidth <= p.clientWidth+1")
    button("Restore to Vault").click()
    expect(modal).to_contain_text("No payment is made")
    expect(modal).to_contain_text("no transaction is signed")
    expect(modal).to_contain_text("6.25000000 QBQ")
    expect(modal).to_contain_text("a"*64+":2")
    expect(modal).to_contain_text("Unlock time")
    expect(modal).to_contain_text("UTC")
    expect(files).to_have_count(0)
    expect(modal.locator("input")).to_have_count(0)
    assert modal.evaluate("p=>p.scrollWidth <= p.clientWidth+1")
    button("Cancel").click()
    assert page.evaluate("calls.at(-1).op") == "find_vault"
    page.evaluate("window.failRestore=true")
    button("Restore to Vault").click()
    button("Restore contract").click()
    expect(panel).to_contain_text("Restore unconfirmed")
    expect(panel).to_contain_text("No local backups found")
    page.evaluate("failRestore=false")
    button("Restore to Vault").click()
    button("Restore contract").evaluate("b=>{b.click();b.click()}")
    expect(panel).to_contain_text("Contract restored")
    assert page.evaluate("calls.filter(x=>x.op==='recover_vault').length") == 2
    assert page.evaluate("calls.at(-1)") == {
        "wallet":"wallet-id","op":"recover_vault","amount":625000000,"txid":"a"*64,
        "vout":2,"unlock":page.evaluate("contract.unlock")}
    expect(button("Restore to Vault")).to_have_count(0)
    button("Open Vault").click()
    assert page.evaluate("pages.length") == 2
    page.evaluate("found.outputs=[{...contract,known:true}]")
    find.click()
    expect(panel).to_contain_text("Saved in Vault")
    expect(button("Restore to Vault")).to_have_count(0)
    expect(button("Open Vault")).to_be_visible()
    for bad in ["null", "{ok:true,outputs:[contract,contract]}",
                "{ok:true,outputs:[{...contract,amount:0}]}","{ok:true,outputs:[{...contract,known:'yes'}]}"]:
        page.evaluate("found="+bad)
        find.click()
        expect(panel).to_contain_text("Vault check unavailable")
        expect(panel).to_contain_text("No local backups found")
        expect(button("Restore to Vault")).to_have_count(0)
    page.evaluate("found={ok:true,outputs:[]}")
    for value in ["null", "{ok:true,restored:-1}", "{ok:false,restored:0,already_tracked:1,unavailable:0}"]:
        page.evaluate("answer=" + value)
        find.click()
        expect(panel).to_contain_text("Could not check local backups")
        expect(panel).not_to_contain_text("Return confirmed")

    # Only one recovery request, even on repeated clicks. A recovered record
    # remains locked until the relevant network clock permits a return.
    page.evaluate("pending=true;answer={ok:true,restored:1,already_tracked:0,unavailable:0}")
    before = page.evaluate("calls.length")
    find.evaluate("b=>{b.click();b.click()}")
    expect(find).to_be_disabled()
    expect(files).to_have_count(0)
    assert page.evaluate("calls.length") == before+1
    page.evaluate("pending=false;resume()")
    expect(panel).to_contain_text("Return tracking restored")
    assert page.evaluate("calls.length") == before+2
    expect(panel).to_contain_text("4.00000000 QBQ")
    expect(panel).to_contain_text("Waiting for the time lock")
    expect(panel).to_contain_text("19 confirmations")
    expect(panel).to_contain_text("Earliest")
    expect(panel).not_to_contain_text("Return confirmed")
    expect(button("Save another copy")).to_be_visible()
    assert panel.evaluate("p=>p.scrollWidth <= p.clientWidth + 1")
    assert panel.locator(".lq-returns").evaluate("p=>p.scrollHeight <= p.clientHeight+1")
    page.evaluate("answer={ok:true,restored:0,already_tracked:1,unavailable:0}")
    find.click()
    expect(panel).to_contain_text("Already tracked")
    expect(panel.locator(".lq-own")).to_have_count(1)
    page.evaluate("found=null")
    find.click()
    expect(panel).to_contain_text("Vault check unavailable")
    expect(panel).to_contain_text("Already tracked")
    expect(panel).to_contain_text("4.00000000 QBQ")
    page.evaluate("found={ok:true,outputs:[]}")
    page.evaluate("answer.unavailable=2")
    find.click()
    expect(panel).to_contain_text("2 unavailable")
    expect(panel.locator(".lq-own")).to_have_count(1)
    button("Details").click()
    expect(title).to_have_text("Lock and return")
    expect(modal).to_contain_text("1"*64)
    expect(modal).to_contain_text("2"*64)
    expect(modal).to_contain_text("0/1")
    button("Done").click()
    download("Save another copy")

    # Monitor the existing job without importing anything. Local time alone
    # can never set a submitted or confirmed state.
    page.evaluate("showJob({unlock:Math.floor(Date.now()/1000)-30})")
    expect(panel).to_contain_text("Checking chain maturity")
    page.evaluate("showJob({return_sent:true})")
    expect(panel).to_contain_text("Return submitted")
    expect(panel).not_to_contain_text("Return confirmed")
    page.evaluate("showJob({return_depth:6})")
    expect(panel).to_contain_text("Return confirmed · 6 blocks")
    button("Recheck return").click()
    expect(panel).to_contain_text("Checking chain maturity")
    assert page.evaluate("calls.at(-1).op") == "recheck"
    page.evaluate("showJob({side:'buy',amount:50000,net:49800,unlock:Math.floor(Date.now()/1000)+86400,auto_list:true})")
    expect(panel).to_contain_text("0.00050000 BTC")
    button("Stop auto-list").click()
    button("Stop listing").click()
    expect(button("Stop auto-list")).to_have_count(0)
    assert page.evaluate("calls.at(-1).op") == "stop"

    # An encrypted copy from another computer remains an optional fallback.
    expect(files).to_have_count(0)
    advanced.click()
    button("Restore return file").click()
    expect(title).to_have_text("Restore return file")
    files.set_input_files({"name":"bad.qbqlock", "mimeType":"text/plain", "buffer":b"wrong"})
    button("Restore return").click()
    expect(page.locator("#toast")).to_contain_text("Invalid return file")
    assert page.evaluate("calls.at(-1).op") == "stop"
    files.set_input_files({"name":"test.qbqlock", "mimeType":"text/plain", "buffer":b"abcdef"})
    button("Restore return").click()
    expect(panel).to_contain_text("Return tracking restored")
    expect(button("Restore return file")).to_have_count(0)
    assert page.evaluate("calls.at(-1)") == {"op":"restore","wallet":"wallet-id","kit":"abcdef"}

    # Never surface results after the selected wallet has changed.
    page.evaluate("found={ok:true,outputs:[contract]};window.waitVault=true")
    find.click()
    page.wait_for_function("!!window.resumeVault")
    page.evaluate("active=false;resumeVault()")
    expect(find).to_be_enabled()
    expect(panel).not_to_contain_text("6.25000000 QBQ")
    expect(panel).not_to_contain_text("4.00000000 QBQ")
    page.evaluate("active=true;waitVault=false")
    find.click()
    button("Restore to Vault").click()
    page.evaluate("active=false")
    button("Restore contract").click()
    expect(panel).not_to_contain_text("6.25000000 QBQ")
    assert page.evaluate("calls.at(-1).op") == "find_vault"
    page.evaluate("active=true;window.waitRestore=true")
    find.click()
    button("Restore to Vault").click()
    button("Restore contract").click()
    page.wait_for_function("!!window.resumeRestore")
    page.evaluate("active=false;resumeRestore()")
    expect(panel).not_to_contain_text("Contract restored")
    expect(panel).not_to_contain_text("6.25000000 QBQ")
    page.evaluate("active=true;waitRestore=false")
    page.evaluate("pending=true;resume=null;answer={ok:true,restored:0,already_tracked:99,unavailable:0}")
    find.click()
    page.wait_for_function("!!window.resume")
    page.evaluate("active=false;resume()")
    expect(find).to_be_enabled()
    expect(panel).not_to_contain_text("Already tracked")
    assert set(page.evaluate("calls.map(c=>c.op)")) == {"recover_local","find_vault","recover_vault",
                                                     "stop","recheck","export","restore"}
    assert not errors, errors
    print("Desktop local recovery, automatic return monitoring and optional backup tests passed.")


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel='chrome')
        try:
            for width in [1140, 390, 320]:
                check(browser.new_page(viewport={"width": width, "height": 850}, service_workers="block"))
        finally:
            browser.close()
