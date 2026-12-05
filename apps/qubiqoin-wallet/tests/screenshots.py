"""Screenshots of the real running wallet, for docs/evidence/wallet.

The release build of the wallet runs headless (its local server, its own DNA
and miner); Microsoft Edge (headless) loads the wallet's page from that server
exactly as the wallet's own window does, and the script clicks and types in
the page. Three sources:

  devnet-run  the data directory the end-to-end run left behind
              (.local/devnet/wallet-app/e2e): two test wallets, mined coins,
              payments, a Q-ID name. Run e2e_devnet.py first.
  fixture     a fresh wallet started with --screenshot-fixture: wherever a
              recovery phrase would be shown, the sample words "example-00"
              ... are shown instead, marked as a sample. No real phrase is
              ever on a screenshot.
  mainnet     the wallet on mainnet, which has not launched.

    python apps/qubiqoin-wallet/tests/screenshots.py [--dev] [--out DIR] [devnet] [fixture] [mainnet]

Passwords typed here are the fake ones of the test wallets; password fields
are masked by the page.
"""

import base64
import io
import json
import os
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from browser import Browser  # noqa: E402
from walletctl import (API_A, API_B, API_F, API_M, P2P_A, P2P_B, P2P_F, P2P_M, PASSWORD_A, PASSWORD_B, ROOT,  # noqa: E402
                       WORK, Node, Wallet, log)

OUT = os.path.join(ROOT, "docs", "evidence", "wallet")
manifest = []
problems = []
DEV = False


COIN = """(() => {
  if (!document.getElementById('modal').hidden || !document.getElementById('cmdk').hidden) return null;
  const e = [...document.querySelectorAll('.emblem')].find(x => x.offsetParent !== null && x.querySelector('.coin-live.is-3d'));
  if (!e) return null;
  const r = e.getBoundingClientRect();
  if (r.width < 10 || r.bottom > innerHeight || r.top < 0) return null;
  return JSON.stringify({x: r.x, y: r.y, width: r.width, height: r.height});
})()"""


def coin_faces(b):
    """The 3D coin turns all the time. A picture taken while it is edge-on shows a thin line
    where the coin is, so a shot waits (at most 12 s) for a moment in which a face is towards
    the reader. The page is only looked at: nothing in it is changed or stopped."""
    from PIL import Image
    for _ in range(40):
        r = b.js(COIN)
        if not r:
            return
        data = b.cmd("Page.captureScreenshot", format="png", clip={**json.loads(r), "scale": 1})["data"]
        px = list(Image.open(io.BytesIO(base64.b64decode(data))).convert("RGB").getdata())
        if sum(1 for (red, _, blue) in px if blue > red + 60) / len(px) > 0.28:
            return
        time.sleep(0.3)


def save(b, name, screen, theme, source, width=1280, height=860):
    coin_faces(b)
    path = os.path.join(OUT, name + ".png")
    size = b.shot(path)
    if size > 400_000:
        # Keep every file small: the same picture with a 256-colour palette.
        from PIL import Image
        Image.open(path).convert("RGB").quantize(256, method=2).save(path, optimize=True)
        size = os.path.getsize(path)
    manifest.append({"file": name + ".png", "screen": screen, "theme": theme, "size": f"{width}x{height}",
                     "data_source": source, "date": time.strftime("%Y-%m-%d"), "bytes": size})
    log(f"  {name}.png  {size // 1024} kB  {screen}")


def set_theme(b, w, theme):
    b.js(f"localStorage.setItem('qbq-theme', {json.dumps(theme)})")
    b.open(w.origin + "/")
    b.wait("!document.getElementById('shell').hidden", 30, "the page")
    b.settle(0.9)


def unlock(b, password):
    b.type("#unlockPw", password)
    b.click("#unlockBtn")
    b.wait("!document.getElementById('app').hidden", 90, "the wallet to open")
    b.settle(1.0)


def tab(b, name, settle=1.2):
    b.click(f'.rail-btn[data-tab="{name}"]')
    b.settle(settle)


def scroll(b, y):
    b.js(f"document.getElementById('page').scrollTop = {int(y)}")
    b.settle(0.5)


def close_modal(b):
    if b.js("!document.getElementById('modal').hidden"):
        b.js("document.getElementById('modalClose').click()")
        b.settle(0.4)


def note(b, where):
    if b.problems:
        problems.extend(f"{where}: {p}" for p in b.problems)
        b.problems.clear()


# ---------------------------------------------------------------- devnet-run

def devnet():
    data = os.path.join(WORK, "e2e")
    if not os.path.isdir(os.path.join(data, "devnet", "wallets")):
        raise SystemExit("run e2e_devnet.py first: its data directory is the source of these screenshots")
    src = "devnet-run"
    node2 = Node(os.path.join(WORK, "e2e-node2"), api=API_B, p2p=P2P_B, peers=[f"127.0.0.1:{P2P_A}"])
    b = Browser()
    w = Wallet(data, dna_api=API_A, dna_p2p=P2P_A, dev=DEV)
    try:
        # The splash, while the DNA is starting: real stages.
        b.open(w.page_url)
        for _ in range(40):
            if b.js("document.getElementById('splashStages').children.length > 0 && !document.getElementById('splash').hidden"):
                break
            time.sleep(0.05)
        save(b, "01-splash-starting-dna-light", "Splash: starting the DNA", "light", src)
        w.wait("ready", lambda s: s["chain"]["stage"] == "ready", 90)
        b.wait("!document.getElementById('shell').hidden", 30, "the page")
        b.settle(1.0)
        # The first wallet of the run is selected for everything below.
        s = w.state()
        # Waiting for blocks below takes longer than a short automatic lock would allow.
        if s["settings"]["auto_lock_minutes"] != 15:
            w.call("/api/settings", {"auto_lock_minutes": 15})
        first = next(x for x in s["wallets"] if x["name"] == "Main wallet")
        if not first["active"]:
            w.call("/api/wallets/use", {"id": first["id"]})
            b.settle(2.0)
        save(b, "02-unlock-light", "Unlock", "light", src)
        unlock(b, PASSWORD_A)
        w.wait("in step", lambda s: s["wallet"] and s["wallet"]["height"] == s["chain"]["height"], 120)
        b.settle(1.5)
        save(b, "03-overview-light", "Overview", "light", src)
        scroll(b, 500)
        save(b, "04-overview-lower-light", "Overview: recent activity, verification, network", "light", src)

        # ---- Mining: stopped, then running with the real miner (it keeps running below)
        tab(b, "mining", 6.0)
        save(b, "05-mining-stopped-light", "Mining: stopped, device detection, reward stages", "light", src)
        b.js("document.getElementById('threadsIn').value = '2'")
        b.click("#mineStart")
        w.wait("the miner to measure its hashrate", lambda s: s["miner"]["phase"] == "mining" and s["miner"]["hashrate_hs"], 600)
        b.settle(2.5)
        save(b, "06-mining-running-light", "Mining: running, measured hashrate, shares", "light", src)
        scroll(b, 430)
        save(b, "07-mining-rewards-calculator-light", "Mining: reward stages and the calculator", "light", src)
        scroll(b, 0)

        # ---- Send: the form, the guard, the review, signing, an interruption, the result
        # Six coins are spent together below, so that signing takes more than one round.
        log("  waiting for six spendable coins (the miner is running)")
        s, _ = w.wait("six spendable coins", lambda s: len(s["wallet"]["coins"]) >= 6, 1800, every=2.0)
        paid = next(r["recipients"][0] for r in s["wallet"]["history"] if r["kind"] == "sent" and r["recipients"])
        tab(b, "send", 1.8)
        b.type("#sendTo", paid)
        b.type("#sendAmt", "2.5")
        b.wait("!!document.getElementById('resolvedAddr')", 20, "the recipient to resolve")
        b.settle(0.6)
        b.js("document.getElementById('sendAdv').open = true")
        b.settle(0.5)
        # Coin control: the six smallest coins, so that signing takes more than one batch.
        b.js("(() => { const boxes = [...document.querySelectorAll('#coinBox input')]; boxes.slice(-6).forEach(x => { if (!x.checked) x.click(); }); })()")
        save(b, "09-send-recipient-guard-light", "Send: resolved address, guard, coin control", "light", src)
        b.click("#reviewBtn")
        b.wait("!document.getElementById('modal').hidden && !!document.getElementById('signBtn')", 60, "the review")
        b.settle(0.8)
        save(b, "10-send-review-light", "Send: review (size, fee, inputs, signing time, guard)", "light", src)
        b.click("#signBtn")
        b.wait("/Signing input/.test(document.getElementById('modalBody').textContent)", 30, "signing to start")
        b.settle(0.3)
        save(b, "11-send-signing-light", "Send: signing progress", "light", src)
        b.click_text("Stop signing")
        b.wait("/Signing was stopped/.test(document.getElementById('modalBody').textContent)", 120, "the interruption")
        b.settle(0.6)
        save(b, "12-send-interrupted-light", "Send: signing interrupted, nothing sent, recoverable", "light", src)
        b.js("(() => { const el = [...document.querySelectorAll('#modal button')].find(e => /^Continue/.test(e.textContent.trim())); el.click(); })()")
        b.wait("/Sent/.test(document.getElementById('modalTitle').parentElement.parentElement.textContent) && /Transaction id/.test(document.getElementById('modalBody').textContent)", 180, "the payment to be sent")
        b.settle(0.6)
        save(b, "13-send-sent-light", "Send: sent", "light", src)
        b.click_text("Done")
        b.settle(0.5)

        # ---- Receive, History and a detail
        tab(b, "receive", 2.0)
        save(b, "14-receive-light", "Receive: fresh address, QR, used addresses, mining address", "light", src)
        tab(b, "history", 1.5)
        save(b, "15-history-light", "History: pending, confirmed, mining payouts", "light", src)
        b.js("(() => { const rows = [...document.querySelectorAll('#histBody tr.clickable')]; const r = rows.find(x => /Sent/.test(x.textContent) && /Confirmed/.test(x.textContent)) || rows[0]; r.click(); })()")
        b.wait("!document.getElementById('modal').hidden", 30, "the detail")
        b.settle(1.0)
        save(b, "16-history-detail-light", "History: transaction detail", "light", src)
        close_modal(b)

        # ---- Q-ID: a lookup in the first wallet
        tab(b, "qid", 1.0)
        b.type("#qidIn", "evidence-name")
        b.click("#qidLookup")
        b.wait("document.getElementById('qidResult').children.length > 0", 30, "the lookup")
        b.settle(0.6)
        save(b, "17-qid-lookup-available-light", "Q-ID: an available name", "light", src)

        # ---- DNA
        tab(b, "dna", 8.0)
        save(b, "18-dna-full-light", "DNA: Full DNA (default), status, health", "light", src)
        scroll(b, 640)
        save(b, "19-dna-map-peers-light", "DNA: map (honest empty state), connected DNA, manual peers", "light", src)
        scroll(b, 0)

        # ---- Settings, Security, About, the command panel, the wallet switcher
        tab(b, "settings")
        save(b, "20-settings-light", "Settings", "light", src)
        scroll(b, 520)
        save(b, "21-settings-updates-network-light", "Settings: updates (not available in this build), network", "light", src)
        tab(b, "security")
        save(b, "22-security-light", "Security center", "light", src)
        tab(b, "about")
        save(b, "23-about-light", "About: origin and licences", "light", src)
        b.click("#cmdBtn")
        b.settle(0.5)
        save(b, "24-command-panel-light", "Command panel (Ctrl+K)", "light", src)
        b.js("document.getElementById('cmdkVeil').click()")
        b.click("#walletChip")
        b.settle(0.5)
        save(b, "25-wallet-switcher-light", "Wallet switcher", "light", src)
        b.click("#walletChip")
        note(b, "devnet light")

        # ---- Dark theme
        set_theme(b, w, "dark")
        tab(b, "overview", 1.5)
        save(b, "26-overview-dark", "Overview", "dark", src)
        tab(b, "send", 1.8)
        b.type("#sendTo", paid)
        b.type("#sendAmt", "1.25")
        b.wait("!!document.getElementById('resolvedAddr')", 20, "the recipient to resolve")
        b.click("#reviewBtn")
        b.wait("!document.getElementById('modal').hidden && !!document.getElementById('signBtn')", 60, "the review")
        b.settle(0.8)
        save(b, "27-send-review-dark", "Send: review", "dark", src)
        b.click_text("Discard", scope="#modal button")
        b.wait("document.getElementById('modal').hidden", 20, "the review to close")
        b.settle(0.6)
        # Effects reduced in Settings: the coin is the still picture, no canvas exists and
        # no drawing loop runs. The page's own counters are read to confirm it.
        tab(b, "settings")
        b.click("#fx-low")
        tab(b, "overview", 1.5)
        quiet = json.loads(b.js("JSON.stringify({live: !!document.querySelector('.coin-live'), running: (window.__qbq3d || {running: 0}).running, fx: document.documentElement.getAttribute('data-fx')})"))
        if quiet["live"] or quiet["running"] or quiet["fx"] != "low":
            problems.append(f"effects reduced, but the 3D coin is still there: {quiet}")
        save(b, "28-overview-reduced-effects-dark", "Overview with effects reduced: the still coin, no blur, nothing animated", "dark", src)
        tab(b, "settings")
        b.click("#fx-high")
        tab(b, "mining", 6.0)
        save(b, "29-mining-running-dark", "Mining: running", "dark", src)
        tab(b, "security")
        save(b, "30-security-dark", "Security center", "dark", src)
        note(b, "devnet dark")

        # ---- Light DNA, through the page's own switch
        tab(b, "mining", 1.0)
        b.click("#mineStop")
        w.wait("mining to stop", lambda s: s["miner"]["phase"] == "stopped", 60)
        tab(b, "dna", 2.0)
        b.type("#lightIn", f"http://127.0.0.1:{API_B}")
        b.click("#modeLight")
        b.settle(0.6)
        save(b, "31-dna-switch-to-light-dialog-dark", "DNA: switching to Light DNA, what changes", "dark", src)
        b.click_text("Use Light DNA")
        w.wait("Light DNA to be ready", lambda s: s["chain"]["mode"] == "light" and s["chain"]["stage"] == "ready" and s["wallet"] and s["wallet"]["height"] == s["chain"]["height"], 300)
        b.settle(7.0)
        save(b, "32-dna-light-dark", "DNA: Light DNA, headers and proofs verified", "dark", src)
        set_theme(b, w, "light")
        tab(b, "dna", 2.0)
        b.click("#modeFull")
        b.settle(0.5)
        b.click_text("Use Full DNA")
        w.wait("Full DNA to be ready", lambda s: s["chain"]["mode"] == "full" and s["chain"]["stage"] == "ready", 300)
        b.settle(1.0)

        # ---- The second wallet owns the name that was transferred to it
        b.click("#walletChip")
        b.settle(0.4)
        b.js("(() => { const it = [...document.querySelectorAll('#switcher .sw-item')].find(x => /Second wallet/.test(x.textContent)); it.click(); })()")
        b.settle(0.5)
        b.click_text("Switch")
        b.wait("!document.getElementById('unlock').hidden", 30, "the unlock screen")
        unlock(b, PASSWORD_B)
        w.wait("in step", lambda s: s["wallet"] and s["wallet"]["height"] == s["chain"]["height"], 120)
        tab(b, "qid", 1.5)
        save(b, "34-qid-your-names-light", "Q-ID: names of the second wallet (renew, change address, transfer)", "light", src)

        # ---- A narrow window
        b.size(430, 860)
        b.settle(0.8)
        tab(b, "overview", 1.2)
        fits = json.loads(b.js("JSON.stringify({quit: document.getElementById('quitBtn').getBoundingClientRect().right, lock: document.getElementById('lockBtn').getBoundingClientRect().left, width: innerWidth})"))
        if fits["quit"] > fits["width"] or fits["lock"] < 0:
            problems.append(f"narrow window: the top bar does not fit: {fits}")
        save(b, "35-overview-narrow-light", "Overview, narrow window", "light", src, 430, 860)
        set_theme(b, w, "dark")
        tab(b, "receive", 2.0)
        save(b, "38-receive-narrow-dark", "Receive, narrow window", "dark", src, 430, 860)
        note(b, "devnet narrow")
    finally:
        b.close()
        try:
            w.call("/api/mining/stop", {})
        except Exception:  # noqa: BLE001
            pass
        log("wallet ended with status", w.quit())
        log("second node ended with status", node2.stop())


# ---------------------------------------------------------------- fixture

def fixture():
    data = os.path.join(WORK, "shots-fixture")
    shutil.rmtree(data, ignore_errors=True)
    src = "fixture"
    b = Browser()
    w = Wallet(data, dna_api=API_F, dna_p2p=P2P_F, extra=["--screenshot-fixture"], dev=DEV)
    try:
        w.wait("ready", lambda s: s["chain"]["stage"] == "ready", 90)
        b.open(w.page_url)
        b.wait("!document.getElementById('onboard').hidden", 30, "onboarding")
        b.settle(1.0)
        save(b, "40-onboarding-welcome-light", "Onboarding: welcome", "light", src)
        b.click("#chooseRestore")
        b.settle(0.6)
        # Not a phrase: the page says at which position the first problem is.
        b.type("#restoreWords", "example-00 example-01 example example-03")
        b.wait("/Position/.test(document.getElementById('onboard').textContent)", 20, "the per-position message")
        b.settle(0.4)
        save(b, "41-onboarding-restore-validation-light", "Onboarding: restore, per-position validation", "light", src)
        b.click_text("Back")
        b.click("#chooseCreate")
        b.settle(0.5)
        b.type("#newPw", "short")
        b.settle(0.8)
        save(b, "42-onboarding-create-weak-password-light", "Onboarding: create, password strength hint", "light", src)
        b.type("#newPw", PASSWORD_A)
        b.js(f"document.querySelectorAll('#onboard input[type=password]')[1].value = {json.dumps(PASSWORD_A)}")
        b.settle(0.8)
        b.click_text("Create wallet")
        b.wait("!document.getElementById('backup').hidden", 120, "the backup screen")
        b.settle(1.0)
        save(b, "43-backup-phrase-sample-light", "Backup: the 24 words (SAMPLE words of the fixture mode)", "light", src)
        b.js("document.getElementById('backup').scrollTop = 600")
        b.settle(0.4)
        b.js("document.querySelector('#backup input[type=checkbox]').click()")
        b.click_text("Continue")
        b.wait("document.querySelectorAll('#backup .quiz input').length === 4", 30, "the four words")
        # The sample words of the fixture are typed back; one wrong first.
        b.js("(() => { for (const i of document.querySelectorAll('#backup .quiz input')) { i.value = 'example-99'; } })()")
        b.click_text("Confirm backup")
        b.wait("document.querySelectorAll('#backup .quiz input[aria-invalid]').length > 0", 30, "the wrong answers to be marked")
        b.settle(0.5)
        save(b, "45-backup-confirm-wrong-light", "Backup: confirming four words, wrong answers marked by position", "light", src)
        b.js("(() => { for (const i of document.querySelectorAll('#backup .quiz input')) { const p = Number(i.dataset.position); i.value = 'example-' + String(p - 1).padStart(2, '0'); } })()")
        b.click_text("Confirm backup")
        b.wait("!document.getElementById('app').hidden", 60, "the wallet")
        b.settle(1.2)
        save(b, "46-first-run-dna-light", "First run: the DNA question (inbound connections, UPnP off)", "light", src)
        b.click_text("Continue")
        b.settle(1.2)
        save(b, "47-overview-empty-light", "Overview of an empty wallet", "light", src)
        tab(b, "security", 1.0)
        b.click("#revealBtn")
        b.wait("!document.getElementById('modal').hidden", 20, "the password dialog")
        b.settle(0.5)
        b.type("#modalBody input[type=password]", PASSWORD_A)
        b.click_text("Continue")
        b.wait("/Hidden again in/.test(document.getElementById('modalBody').textContent)", 60, "the words")
        b.settle(0.6)
        save(b, "50-security-reveal-sample-light", "Security: the phrase with its countdown (SAMPLE words of the fixture mode)", "light", src)
        b.click_text("Hide now")
        note(b, "fixture light")
        set_theme(b, w, "dark")
        tab(b, "security", 1.0)
        b.click("#revealBtn")
        b.type("#modalBody input[type=password]", PASSWORD_A)
        b.click_text("Continue")
        b.wait("/Hidden again in/.test(document.getElementById('modalBody').textContent)", 60, "the words")
        b.settle(0.6)
        b.click_text("Hide now")
        note(b, "fixture dark")
    finally:
        b.close()
        log("wallet ended with status", w.quit())
        shutil.rmtree(data, ignore_errors=True)


# ---------------------------------------------------------------- mainnet

def mainnet():
    data = os.path.join(WORK, "shots-mainnet")
    shutil.rmtree(data, ignore_errors=True)
    src = "mainnet (not launched)"
    b = Browser()
    w = Wallet(data, network="mainnet", dna_api=API_M, dna_p2p=P2P_M, dev=DEV)
    try:
        b.open(w.page_url)
        b.wait("!document.getElementById('prelaunch').hidden", 30, "the pre-launch screen")
        b.settle(1.2)
        save(b, "60-mainnet-not-launched-light", "Mainnet before launch: the whole window", "light", src)
        set_theme(b, w, "dark")
        save(b, "61-mainnet-not-launched-dark", "Mainnet before launch: the whole window", "dark", src)
        b.size(430, 860)
        b.settle(0.8)
        note(b, "mainnet")
    finally:
        b.close()
        log("wallet ended with status", w.quit())
        shutil.rmtree(data, ignore_errors=True)


def main():
    global OUT, DEV
    args = sys.argv[1:]
    DEV = "--dev" in args
    if "--out" in args:
        OUT = os.path.abspath(args[args.index("--out") + 1])
        args.remove(args[args.index("--out") + 1])
    which = [a for a in args if not a.startswith("--")] or ["devnet", "fixture", "mainnet"]
    os.makedirs(OUT, exist_ok=True)
    for name in which:
        log(name)
        {"devnet": devnet, "fixture": fixture, "mainnet": mainnet}[name]()
    path = os.path.join(OUT, "manifest.json")
    old = []
    if os.path.exists(path):
        with open(path, "r", encoding="utf-8") as f:
            old = [e for e in json.load(f).get("screenshots", []) if e["file"] not in {m["file"] for m in manifest}]
    entries = sorted(old + manifest, key=lambda e: e["file"])
    with open(path, "w", encoding="utf-8") as f:
        json.dump({
            "what": "Screenshots of the real running QUBIQOIN wallet (release build), taken in headless Microsoft Edge from the wallet's own local server.",
            "how": "python apps/qubiqoin-wallet/tests/screenshots.py (after e2e_devnet.py)",
            "data_sources": {
                "devnet-run": "the state the end-to-end run left on a private Devnet of this computer; test coins without value",
                "fixture": "the wallet started with --screenshot-fixture: sample words (example-00 ...) stand in for a recovery phrase; no real phrase is on any screenshot",
                "mainnet (not launched)": "the wallet on mainnet, which has no chain yet",
            },
            "screenshots": entries,
        }, f, indent=1)
    log(f"{len(manifest)} screenshots written, {len(entries)} in the manifest")
    if problems:
        log("PAGE PROBLEMS (console errors, exceptions, policy violations):")
        for p in problems:
            log("  " + p)
    else:
        log("the page reported no console error, exception or policy violation")


if __name__ == "__main__":
    main()
