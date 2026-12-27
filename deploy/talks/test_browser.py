"""Offline browser checks. Pass the path to a freshly built .com directory.

Every request is intercepted. Only the disposable Talks API on loopback is
contacted. Passwords and one-use codes belong to this temporary fixture only.
"""
import argparse
import http.client
import json
import mimetypes
from pathlib import Path
import subprocess
import tempfile
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

FIXTURE = r"""
import {randomUUID} from 'node:crypto';
import {once} from 'node:events';
import {Store,credential} from './store.mjs';
import {talksServer} from './api.mjs';
const database=process.argv[1], password=randomUUID(), guestPassword=randomUUID();
const db=new Store(database);
db.activateFounder(await credential(password));
const founder=await db.authenticate('zarazi',password,false,db.founderCode());
for(const name of ['nova','alex','rhea','community_reader_1234567']){
  await db.authenticate(name,guestPassword,true);
}
db.moderate(founder,{action:"verify",username:"nova"});
const first=db.post("nova","Where can I see whether a payment has been confirmed?");
db.post("alex","Open History and select the payment. You can copy its transaction ID there.","general",first.id);
db.post("rhea","I use the explorer to look up the transaction ID.");
db.post("nova","Thank you @alex. I can see the block height now.");
db.post("zarazi","Keep your recovery words offline. Never paste them into a chat or a website.");
db.post("community_reader_1234567","Does each wallet have its own backup?");
db.react('rhea',first.id,'👍');
db.logout(founder);
const code=db.founderCode();
db.close();
const server=talksServer({database});
server.listen(0,'127.0.0.1');
await once(server,'listening');
// Return disposable fixture credentials only to the parent test runner.
process.stdout.write(JSON.stringify({port:server.address().port,password,code,guestPassword})+"\n");
process.stdin.once('data',()=>server.close(()=>process.exit(0)));
"""


def intercept(route, site, port):
    request = route.request
    url = urlsplit(request.url)
    if url.hostname != "qubiqoin.com" or url.scheme != "https":
        return route.abort()
    if url.path.startswith("/api/talks/"):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
        try:
            headers = request.all_headers()
            # Interception runs before Chrome supplies fetch metadata on some builds.
            headers.setdefault("sec-fetch-site","same-origin")
            headers.update({"host": "qubiqoin.com", "x-real-ip": "192.0.2.42"})
            conn.request(request.method, url.path + ("?" + url.query if url.query else ""),
                         request.post_data_buffer, headers)
            response = conn.getresponse()
            return route.fulfill(status=response.status, headers=dict(response.getheaders()), body=response.read())
        finally:
            conn.close()
    path = (site / url.path.lstrip("/")).resolve()
    if path.is_dir():
        path /= "index.html"
    if not path.is_relative_to(site) or not path.is_file():
        return route.abort()
    content = "application/javascript" if path.suffix == ".js" else mimetypes.guess_type(path)[0]
    return route.fulfill(path=path, content_type=content or "application/octet-stream")


def exercise(browser, site, auth, shots):
    errors = []

    def visit(path="/talks/", touch=False):
        context = browser.new_context(viewport={"width": 1440, "height": 940}, service_workers="block",
                                      has_touch=touch, is_mobile=touch)
        context.route("**/*", lambda route: intercept(route, site, auth["port"]))
        page = context.new_page()
        page.on("pageerror", lambda error: errors.append(error.name))
        page.on("dialog", lambda dialog: dialog.accept())
        page.set_default_timeout(6500)
        page.goto("https://qubiqoin.com" + path)
        page.wait_for_selector("#messages .talk-row")
        page.evaluate("document.fonts.ready")
        return page

    def capture(page, name, width, height):
        page.set_viewport_size({"width": width, "height": height})
        page.evaluate("new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))")
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), name
        assert page.evaluate("""() => [...document.querySelectorAll(
          '.talk-head,.talk-feed,.talk-row,.talk-compose,.talk-members,.talk-online-list,.talk-admin-main,#adminUsers,.talk-member,.talk-analytics'
        )].every(el => !el.clientWidth || el.scrollWidth <= el.clientWidth + 1)"""), name
        if page.locator("#adminSearch").is_visible():
            assert page.locator("#adminSearch").bounding_box()["width"] >= (240 if width >= 701 else 155), name
            assert page.locator("#adminFilter").bounding_box()["width"] >= 180, name
        if shots:
            shots.mkdir(exist_ok=True, parents=True)
            page.screenshot(path=shots / (name + ".png"), animations="disabled")

    guest = visit()
    expect(guest.locator(".post-author .talk-verified")).to_have_count(3)
    expect(guest.locator("#openModeration")).to_be_hidden()
    expect(guest.locator(".talk-members")).to_be_visible()
    expect(guest.locator(".talk-count")).to_have_text("0")
    expect(guest.locator(".talk-online-list .talk-name")).to_have_count(0)
    assert guest.locator(".talk-members").bounding_box()["x"] >= guest.locator(".talk-main").bounding_box()["width"] - 1
    capture(guest, "talks-guest", 1440, 940)
    capture(guest, "talks-phone", 390, 844)
    moderator = visit("/talks/#moderation")
    expect(moderator.locator("#talksName")).to_have_value("zarazi")
    moderator.fill("#talksPassword", auth["password"])
    moderator.fill("#founderCode", auth["code"])
    moderator.click("#authAction")
    moderator.wait_for_selector("#adminUsers .talk-member")
    moderator.click("#adminReload")
    expect(moderator.locator("#adminStats strong").first).to_have_text("1")
    capture(moderator, "talks-admin", 1440, 940)
    capture(moderator, "talks-admin-tablet", 768, 924)
    capture(moderator, "talks-admin-compact", 320, 740)
    capture(moderator, "talks-admin-phone", 390, 844)
    moderator.click('[data-admin="visitors"]')
    moderator.click("#adminRange summary")
    expect(moderator.locator("#adminRange tr")).to_have_count(13)
    capture(moderator, "talks-presence-phone", 320, 720)
    capture(moderator, "talks-presence", 1280, 890)
    moderator.click('[data-admin="members"]')
    moderator.fill("#adminSearch", "alex")
    moderator.locator("#adminQuery button").click()
    expect(moderator.locator("#adminUsers .talk-member")).to_have_count(1)
    moderator.click('[data-operation="verify"]')
    expect(moderator.locator('[data-operation="unverify"]')).to_be_visible()
    guest.click("#refreshRoom")
    expect(guest.locator(".post-author .talk-verified")).to_have_count(4)
    guest.click("#showOnline")
    expect(guest.locator("#onlineDrawer .talk-count")).to_have_text("1")
    expect(guest.locator("#onlineDrawer .talk-name")).to_have_count(0)
    guest.keyboard.press("Escape")
    moderator.click('[data-operation="unverify"]')
    expect(moderator.locator('[data-operation="verify"]')).to_be_visible()
    guest.click("#refreshRoom")
    expect(guest.locator(".post-author .talk-verified")).to_have_count(3)
    moderator.click('[data-operation="mute"]')
    expect(moderator.locator('[data-operation="unmute"]')).to_be_visible()
    moderator.click('[data-operation="unmute"]')
    moderator.click('[data-operation="ban"]')
    expect(moderator.locator('[data-operation="unban"]')).to_be_visible()
    moderator.click('[data-operation="unban"]')
    expect(moderator.locator('[data-operation="ban"]')).to_be_visible()
    moderator.select_option("#adminFilter", "verified")
    expect(moderator.locator("#adminCount")).to_have_text("No results")
    moderator.click('[data-admin="actions"]')
    expect(moderator.locator("#adminAudit")).to_contain_text("Revoke badge")
    moderator.click("#closeModeration")
    expect(moderator.locator("#adminUsers")).to_be_empty()
    capture(moderator, "talks-founder-small", 320, 760)
    moderator.locator("#talkAccount").click()
    moderator.click("#logout")
    moderator.wait_for_selector("#talksAuth")
    guest.click("#talkAccount")
    guest.fill("#talksName", "alex")
    guest.fill("#talksPassword", auth["guestPassword"])
    guest.click("#authAction")
    guest.wait_for_selector("#composer")
    expect(guest.locator("#openModeration")).to_be_hidden()
    reader = visit(touch=True)
    reader.click("#talkAccount")
    reader.fill("#talksName", "nova")
    reader.fill("#talksPassword", auth["guestPassword"])
    reader.click("#authAction")
    reader.wait_for_selector("#composer")
    expect(reader.locator(".talk-online-list .talk-name")).to_have_count(2)
    expect(reader.locator(".talk-online-list .talk-verified")).to_have_count(1)
    capture(reader, "talks-members", 1280, 840)
    reader.locator(".talk-online-list b", has_text="@alex").click()
    expect(reader.locator("#message")).to_have_value("@alex ")
    capture(reader, "talks-touch", 320, 740)
    expect(reader.locator(".talk-members")).to_be_hidden()
    reader.click("#showOnline")
    capture(reader, "talks-drawer", 390, 844)
    reader.locator("#onlineDrawer b", has_text="@nova").click()
    expect(reader.locator("#onlineDrawer")).to_be_hidden()
    expect(reader.locator("#message")).to_have_value("@alex @nova ")
    expect(reader.locator("#message")).to_be_focused()
    reader.click("#showOnline")
    reader.set_viewport_size({"width": 1280, "height": 840})
    expect(reader.locator("#onlineDrawer")).to_be_hidden()
    expect(reader.locator(".talk-members")).to_be_visible()
    guest.click("#refreshRoom")
    expect(guest.locator(".talk-count")).to_have_text("2")
    reader.click("#talkAccount")
    reader.click("#logout")
    reader.wait_for_selector("#talksAuth")
    guest.click("#refreshRoom")
    expect(guest.locator(".talk-count")).to_have_text("1")
    guest.locator("#message").fill("@no")
    expect(guest.locator("#talkMentions")).to_be_visible()
    capture(guest, "talks-mention", 390, 844)
    guest.press("#message","Escape")
    guest.fill("#message","")
    guest.evaluate("window.qbqToggleTheme()")
    capture(guest, "talks-theme", 1440, 940)
    capture(guest, "talks-theme-phone", 390, 844)
    guest.locator(".talk-add-reaction").first.click()
    expect(guest.locator(".talk-reaction-picker")).to_be_visible()
    guest.keyboard.press("Escape")
    guest.evaluate("location.hash='moderation'")
    guest.wait_for_selector("#accountPanel")
    expect(guest.locator("#moderation")).to_be_hidden()
    expect(guest.locator("#adminUsers")).to_be_empty()
    assert not errors, errors
    print("Talks browser checks passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", type=Path)
    parser.add_argument("--shots", type=Path, help="optional directory for local TEST screenshots")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="talks-ui-") as tmp, sync_playwright() as pw:
        assert (args.site / "talks/index.html").is_file(), "Build the website first."
        server = subprocess.Popen(["node", "--input-type=module", "-e", FIXTURE, str(Path(tmp) / "room.db")],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=Path(__file__).resolve().parent)
        try:
            credentials = json.loads(server.stdout.readline())
            chromium = pw.chromium.launch(args=["--host-resolver-rules=MAP * ~NOTFOUND"])
            try:
                exercise(chromium, args.site.resolve(), credentials, args.shots)
            finally:
                chromium.close()
        finally:
            if server.poll() is None:
                server.stdin.write(b"q")
                server.stdin.flush()
                server.wait(timeout=10)
