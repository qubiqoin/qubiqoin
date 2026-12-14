"""Exercise the packaged desktop chat with the local studio devnet and a mock feed.

Use the same environment as studio.py. No user account, message or credentials
are sent to the public service. The founder shortcut only resolves a URL in
the headless wallet. The website separately authorizes every moderation action.
"""
import os
from pathlib import Path
import shutil
import sys
import tempfile
from urllib.parse import parse_qs, urlsplit

from playwright.sync_api import expect, sync_playwright
from walletctl import PASSWORD_A, ROOT, WORK, Wallet


def check_actions(page, room, writes):
    """Exercise compact controls at the smallest supported test viewport."""
    stream = room.locator("#messages")
    mira = stream.locator(".talk-row[data-id='6']")
    original = stream.locator(".talk-row[data-id='4']")
    message = room.locator("#message")
    add = mira.get_by_role("button", name="Add reaction", exact=True)
    picker = mira.locator(".talk-reaction-picker")
    thumb = picker.get_by_role("button", name="👍", exact=True)
    count = mira.get_by_role("button", name="👍 1", exact=True)
    expect(stream.get_by_role("button", name="👍 2", exact=True)).to_have_count(1)
    expect(stream.locator(".talk-reaction-picker")).to_have_count(0)
    expect(mira.get_by_role("button", name="👍", exact=True)).to_have_count(0)
    add.click()
    expect(thumb).to_be_visible()
    expect(thumb).to_be_focused()
    page.keyboard.press("ArrowRight")
    expect(picker.get_by_role("button").nth(1)).to_be_focused()
    assert picker.evaluate("""p => {
        const r = p.getBoundingClientRect();
        return r.left >= -1 && r.right <= innerWidth + 1 && r.top >= -1 &&
            r.bottom <= innerHeight + 1 && p.scrollWidth <= p.clientWidth + 1;
    }""")
    add.click()
    expect(picker).to_have_count(0)
    add.click()
    page.keyboard.press("Escape")
    expect(picker).to_have_count(0)
    add.click()
    message.click()
    expect(picker).to_have_count(0)
    assert not writes
    add.click()
    thumb.click()
    expect(count).to_be_visible()
    expect(picker).to_have_count(0)
    count.click()
    expect(count).to_have_count(0)
    assert writes == [{"id": 6, "emoji": "👍"}] * 2

    message.fill("Ask @mi")
    options = room.locator("#talkMentions [role=option]")
    selected = room.locator('#talkMentions [role=option][aria-selected="true"]')
    expect(options).to_have_count(2)
    expect(selected).to_have_count(1)
    first = selected.get_attribute("id")
    expect(message).to_have_attribute("aria-activedescendant", first)
    message.press("ArrowDown")
    expect(selected).not_to_have_attribute("id", first)
    expect(message).to_have_attribute("aria-activedescendant", selected.get_attribute("id"))
    handle = next(name for name in ("@mira", "@miles") if name in selected.inner_text())
    message.press("Enter")
    expect(message).to_have_value("Ask " + handle + " ")
    expect(options.first).to_be_hidden()
    message.fill("Ask @mi")
    options.filter(has_text="@mira").click()
    expect(message).to_have_value("Ask @mira ")
    expect(message).to_be_focused()
    assert len(writes) == 2

    message.fill("Thank you ")
    original.get_by_role("button", name="Reply", exact=True).click()
    quote = room.locator("#composer .talk-quote")
    expect(quote).to_contain_text("@noah")
    mira.get_by_role("button", name="Mention @mira", exact=True).click()
    expect(message).to_have_value("Thank you @mira ")
    expect(quote).to_contain_text("@noah")
    page.keyboard.insert_text("and @demo_member <b>for this</b>")
    text = "Thank you @mira and @demo_member <b>for this</b>"
    room.locator("#post").click()
    reply = stream.locator(".talk-row[data-id='7']")
    expect(reply.locator("p")).to_have_text(text)
    expect(reply.locator("p b")).to_have_count(0)
    expect(reply.locator("p .talk-mention").filter(has_text="@mira")).to_have_count(1)
    expect(reply.locator("p .talk-mention-self")).to_have_text("@demo_member")
    expect(quote).to_be_hidden()
    expect(message).to_have_value("")
    assert writes[2:] == [{"text": text, "replyTo": 4}]

    # Make the source leave the viewport before following the quote.
    stream.evaluate("el => el.scrollTop = el.scrollHeight")
    author = original.locator(".post-author")
    expect(author).not_to_be_in_viewport()
    reply.locator(".talk-excerpt").click()
    expect(author).to_be_in_viewport()
    assert len(writes) == 3


def check(page, wallet):
    viewer = "demo_member"
    posts = [
        ("zarazi", "Welcome to Talks. Keep passwords and recovery words private."),
        ("mira", "Where can I find the illustrated wallet guide?"),
        ("demo_member", "Open Learn and choose Illustrated guides. The wallet section covers backup and recovery."),
        ("noah", "Does a Q-ID card include the payment address?"),
        ("zarazi", "Yes. Verify the full address before sending a payment."),
        ("mira", "Thanks! The guide is easy to follow on my phone."),
    ]
    messages = [
        dict(id=i, username=user, founder=user == "zarazi", text=text, pinned=False,
             createdAt=f"2026-12-13T15:{i+10:02d}:00Z", replyTo={3: 2, 5: 4}.get(i),
             reactions={"👍": 2} if i == 1 else {})
        for i, (user, text) in enumerate(posts, 1)
    ]
    errors, writes = [], []
    page.on("pageerror", lambda err: errors.append(str(err)))

    def feed(route):
        request = route.request
        assert request.url.startswith(wallet.origin + "/api/talks")
        if request.method == "POST":
            # Only the mock owns these writes. Do not allow an unexpected
            # chat operation to reach the desktop wallet or the internet.
            assert request.url == wallet.origin + "/api/talks" and viewer == "demo_member"
            data = request.post_data_json
            if "emoji" in data:
                assert data == {"id": 6, "emoji": "👍"}
                item = messages[5]
                item["reactions"] = {} if item["reactions"] else {"👍": 1}
            else:
                assert set(data) == {"replyTo", "text"} and data["replyTo"] == 4
                messages.append(dict(id=7, username=viewer, founder=False, pinned=False,
                                     reactions={}, createdAt="2026-12-13T15:17:00Z", **data))
            writes.append(data)
            route.fulfill(json={"ok": True})
            return
        assert request.method == "GET"
        query = parse_qs(urlsplit(request.url).query)
        assert not query.keys() - {"before"}
        earlier = "before" in query
        if earlier:
            assert query["before"] == ["3"]
        people = [dict(username=user, founder=user == "zarazi") for user in dict.fromkeys(u for u, _ in posts)]
        people.append(dict(username="miles", founder=False))
        route.fulfill(json=dict(messages=messages[:2] if earlier else messages[2:],
                                username=viewer, members=people, online=len(people), pinned=None,
                                nextBefore=None if earlier else 3))

    page.route("**/api/talks*", feed)
    first = next(w for w in wallet.state()["wallets"] if w["name"] == "Main wallet")
    if not first["active"]:
        wallet.call("/api/wallets/use", {"id": first["id"]})
    page.goto(wallet.page_url)
    page.fill("#unlockPw", PASSWORD_A)
    page.click("#unlockBtn")
    expect(page.locator("#app")).to_be_visible(timeout=60000)
    page.click('[data-tab="talks"]')
    room = page.locator("#view-talks")
    expect(room.locator(".talk-row")).to_have_count(4)
    expect(room.locator(".talk-channel,.talk-rail")).to_have_count(0)
    room.get_by_role("button", name="Load earlier messages").click()
    expect(room.locator(".talk-row")).to_have_count(6)
    expect(room.locator(".talk-excerpt").first).to_contain_text("@mira")
    room.get_by_role("button", name="Find", exact=True).click()
    page.fill("#talkSearch", "@zarazi")
    expect(room.locator(".talk-row:visible")).to_have_count(2)
    page.press("#talkSearch", "Escape")
    page.locator("#messages").focus()
    page.locator("#messages").evaluate("el => el.blur()")
    expect(room.locator(".talk-row:visible")).to_have_count(6)
    for width, height in [(1500, 1050), (390, 844), (320, 680)]:
        page.set_viewport_size(dict(width=width, height=height))
        page.wait_for_timeout(250)
        assert room.evaluate("""root => {
            const page = document.getElementById("page").getBoundingClientRect();
            const stream = root.querySelector("#messages").getBoundingClientRect();
            const composer = root.querySelector("#composer").getBoundingClientRect();
            return stream.width >= page.width - 3 && stream.height > page.height * 0.5 &&
              composer.bottom <= innerHeight + 1 && root.scrollWidth <= root.clientWidth + 1;
        }"""), f"Chat does not fill the available space at {width}"
        if width == 1500 and "--shots" in sys.argv:
            page.screenshot(path=Path(ROOT) / "docs/images/wallet-talks.png", animations="disabled")
    check_actions(page, room, writes)
    page.click("#talkAccount")
    dialog = room.locator("dialog")
    expect(dialog).to_be_visible()
    expect(dialog.get_by_text("Moderation")).to_be_hidden()
    page.keyboard.press("Escape")
    viewer = "zarazi"
    page.set_viewport_size(dict(width=1440, height=900))
    page.click("#refreshRoom")
    expect(room.locator("#talkAccount")).to_have_text("@zarazi")
    page.click("#talkAccount")
    with page.expect_response(wallet.origin + "/api/open") as response:
        dialog.get_by_text("Moderation").click()
    opened = response.value.json()
    assert opened["url"] == "https://qubiqoin.com/talks/#moderation" and not opened["opened"]
    assert not errors, errors
    print("Verified responsive chat, history, search, reactions, mentions, replies and the founder shortcut.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="qbq-talks-ui-") as tmp, sync_playwright() as pw:
        source = Path(os.environ.get("QBQ_STUDIO_DATA", Path(WORK) / "e2e"))
        profile = Path(tmp) / "dev"
        shutil.copytree(source / "devnet", profile / "devnet")
        desktop = Wallet(str(profile), dna_api=42935, dna_p2p=42934)
        browser = pw.chromium.launch()
        try:
            desktop.wait("ready", lambda s: s["chain"]["stage"] == "ready", 70)
            check(browser.new_page(viewport={"width": 1500, "height": 1050}, timezone_id="UTC"), desktop)
        finally:
            browser.close()
            desktop.quit()
            desktop.out.close()
