"""Development helper: looks at the page of a debug build quickly.

Starts the debug wallet (page files read from the source tree, release DNA
and miner) on a scratch data directory, opens it in headless Edge, walks
through the tabs and writes screenshots to .local/devnet/wallet-app/shots-dev.
Not part of the recorded evidence: that is screenshots.py with the release
build.

    python apps/qubiqoin-wallet/tests/dev_look.py [--dark] [--narrow] [--mine] [tab ...]
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from browser import Browser  # noqa: E402
from walletctl import PASSWORD_A, WORK, Wallet, log  # noqa: E402

TABS = ["overview", "send", "receive", "history", "qid", "mining", "dna", "settings", "security", "about"]


def main():
    args = sys.argv[1:]
    dark = "--dark" in args
    narrow = "--narrow" in args
    mine = "--mine" in args
    tabs = [a for a in args if not a.startswith("--")] or TABS
    data = os.path.join(WORK, "probe1")
    out = os.path.join(WORK, "shots-dev")
    w = Wallet(data, dna_api=42721, dna_p2p=42720, dev=True)
    b = None
    try:
        w.wait("ready", lambda s: s["chain"]["stage"] == "ready", 60)
        s = w.state()
        if not s["wallets"]:
            w.call("/api/wallets/create", {"name": "Probe", "password": PASSWORD_A})
            w.call("/api/lock", {})
        b = Browser(width=430 if narrow else 1280, height=860)
        b.open(w.page_url)
        if dark:
            b.js("localStorage.setItem('qbq-theme','dark')")
            b.open(w.origin + "/")
        b.wait("!document.getElementById('shell').hidden", 20, "shell")
        b.settle(1.0)
        tag = ("-dark" if dark else "") + ("-narrow" if narrow else "")
        log("unlock", b.shot(os.path.join(out, f"01-unlock{tag}.png")))
        b.type("#unlockPw", PASSWORD_A)
        b.click("#unlockBtn")
        b.wait("!document.getElementById('app').hidden", 60, "app")
        b.settle(1.2)
        if b.js("!document.getElementById('modal').hidden"):
            log("firstrun", b.shot(os.path.join(out, f"02-firstrun{tag}.png")))
            b.click_text("Continue")
            b.settle(1.0)
        if mine:
            w.call("/api/mining/start", {"backend": "cpu", "max_cpu": 50, "threads": 2})
            w.wait("payout", lambda s: s["wallet"] and s["wallet"]["balance"]["available"] > 0, 300)
        for t in tabs:
            b.click(f'.rail-btn[data-tab="{t}"]')
            b.settle(7.5 if t in ("mining", "dna") else 1.6)
            log(t, b.shot(os.path.join(out, f"10-{t}{tag}.png")))
        if b.problems:
            log("PAGE PROBLEMS:", json.dumps(b.problems, indent=1)[:4000])
        else:
            log("no console errors, exceptions or policy violations")
    finally:
        if b:
            b.close()
        try:
            w.call("/api/mining/stop", {})
        except Exception:
            pass
        log("quit code", w.quit())


if __name__ == "__main__":
    main()
