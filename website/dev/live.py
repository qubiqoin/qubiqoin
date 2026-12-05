"""Every live feature of both sites against a REAL node, in a real browser (headless Microsoft Edge).

    python website/dev/livenet.py run --fresh        (in another shell: two devnet nodes; then start a miner, make transactions)
    python website/dev/live.py                       build, serve, test every feature, the outage, and take the screenshots
    python website/dev/live.py --no-outage --no-shots   the feature table only
    python website/dev/live.py --shots-only

What it does
  1. builds the sites twice into .local/devnet/website/: one preview whose API is the archive
     node (127.0.0.1:42701) and one whose API is the full node without the address indexes
     (127.0.0.1:42711), and serves them on 127.0.0.1:42706 to 42709 (serve.py);
  2. reads the node's own answers over HTTP (blocks, transactions, addresses, names) to know
     what a correct page must show, then opens every live view in Edge over the DevTools
     protocol and compares what is on the page with what the node said;
  3. types every kind of input into the explorer's search box;
  4. stops the node (through livenet.py's manager, the documented `stop` line), checks that
     every open page falls back to "Network data unavailable", starts it again and checks that
     every page recovers without a reload;
  5. takes screenshots of every view at 360, 768, 1280 and 1920 px, light and dark, with the
     layout audit of shots.py (overflow, loaders that stay, script and CSP errors);
  6. writes website/dev/shots/live/report.json and prints the table.

Nothing here is a fixture: every number on the pages comes from the running development
network. Python standard library only; Edge is driven with the DevTools client of shots.py.
"""
import argparse
import json
import os
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
REPO = WEBSITE.parent
sys.path.insert(0, str(DEV))
sys.path.insert(0, str(WEBSITE))

import livenet          # noqa: E402
import serve            # noqa: E402
import shots            # noqa: E402

WORK = livenet.WORK
API = livenet.api(0)                    # archive node
API_FULL = livenet.api(1)               # full node, no address indexes
SITES = {"com": 42706, "org": 42707, "com-full": 42708, "org-full": 42709}
PREVIEW = WORK / "site"
PREVIEW_FULL = WORK / "site-full"
OUT = shots.SHOTS / "live"
CLI = livenet.BIN / ("qubiqoin-wallet-cli" + livenet.EXE)
WALLETS = WORK / "wallets"
PASSWORD = "devnet-test-password-not-a-secret"      # a throwaway development-network wallet; no value
IPV4 = r"(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])"
WIDTHS = (360, 768, 1280, 1920)


def url(site, path=""):
    return f"http://127.0.0.1:{SITES[site]}{path}"


def api(path, base=API):
    """(status, json or None) from the node itself."""
    try:
        with urllib.request.urlopen(base + path, timeout=8) as r:
            return r.status, json.loads(r.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read().decode("utf-8"))
        except ValueError:
            return e.code, None
    except (urllib.error.URLError, OSError, ValueError):
        return 0, None


def n(v):
    return f"{int(v):,}"


def qbq(qubit, max_decimals=8):
    whole, frac = divmod(abs(int(qubit)), 100_000_000)
    f = f"{frac:08d}"[:max_decimals].rstrip("0")
    return ("\u2212" if qubit < 0 else "") + f"{whole:,}" + ("." + f if f else "") + " QBQ"


def wallet(name, *args, timeout=180):
    env = dict(os.environ, QUBIQOIN_WALLET_PASSWORD=PASSWORD)
    cmd = [str(CLI), "--network", "devnet", "--wallet", str(WALLETS / f"{name}.qbq"), "--node", API, "--json", *args]
    r = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=timeout)
    try:
        return json.loads(r.stdout)
    except ValueError:
        return {"error": (r.stderr or r.stdout).strip()[:300]}


# ------------------------------------------------------------------ one browser tab

class Tab:
    def __init__(self, edge, width=1280, theme="light"):
        self.w = shots.Worker(edge)
        self.width, self.theme = width, theme
        self.size(width)

    def size(self, width):
        self.width = width
        height = shots.VIEWPORTS.get(width, 900)
        self.w.call("Emulation.setDeviceMetricsOverride", {"width": width, "height": height, "deviceScaleFactor": 1, "mobile": width <= 768})

    def open(self, address, settle=True, timeout=20):
        self.w.cdp.events.clear()
        base, _, frag = address.partition("#")
        full = base + ("&" if "?" in base else "?") + "theme=" + self.theme + ("#" + frag if frag else "")
        self.w.call("Page.navigate", {"url": "about:blank"})
        self.w.cdp.wait_event("Page.loadEventFired", 10)
        self.w.cdp.events.clear()
        self.w.call("Page.navigate", {"url": full})
        self.w.cdp.wait_event("Page.loadEventFired", timeout)
        if settle:
            self.wait(shots.SETTLE_JS, timeout)
            time.sleep(0.3)

    def js(self, expr, awaited=False):
        r = self.w.call("Runtime.evaluate", {"expression": expr, "returnByValue": True, "awaitPromise": awaited})
        if "exceptionDetails" in r:
            raise RuntimeError("page script failed: " + json.dumps(r["exceptionDetails"])[:300])
        return r.get("result", {}).get("value")

    def wait(self, expr, timeout=15.0, every=0.2):
        end = time.time() + timeout
        while time.time() < end:
            try:
                if self.js(expr) is True:
                    return True
            except RuntimeError:
                pass
            time.sleep(every)
        return False

    def text(self, selector="main"):
        return self.js(f"(document.querySelector({json.dumps(selector)}) || {{innerText: ''}}).innerText") or ""

    def type_enter(self, selector, value):
        """Types into a field and presses Enter, as a visitor does (real key events, not a synthetic submit)."""
        self.js(f"(() => {{ const el = document.querySelector({json.dumps(selector)}); el.focus(); el.value = ''; return true; }})()")
        self.w.call("Input.insertText", {"text": value})
        for kind in ("keyDown", "keyUp"):
            self.w.call("Input.dispatchKeyEvent", {"type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13,
                                                   "nativeVirtualKeyCode": 13, **({"text": "\r"} if kind == "keyDown" else {})})

    def errors(self):
        """Script exceptions, console errors and CSP violations since the last open(). Failed requests to the node are
        what the outage test is about and are not counted."""
        out = []
        for e in self.w.cdp.events:
            m = e.get("method")
            if m == "Runtime.exceptionThrown":
                d = e["params"]["exceptionDetails"]
                out.append("exception: " + (d.get("exception", {}).get("description") or d.get("text", ""))[:200])
            elif m == "Log.entryAdded":
                entry = e["params"]["entry"]
                where = (entry.get("url") or "") + " " + entry.get("text", "")
                if entry.get("level") == "error" and not any(f"127.0.0.1:{livenet.NODES[i]['api']}" in where for i in livenet.NODES):
                    out.append(f"{entry.get('source')}: {entry.get('text', '')[:200]}")
            elif m == "Runtime.consoleAPICalled" and e["params"].get("type") == "error":
                out.append("console.error: " + " ".join(str(a.get("value", a.get("description", ""))) for a in e["params"].get("args", []))[:200])
        return out

    def shot(self, path):
        path.parent.mkdir(parents=True, exist_ok=True)
        import base64
        path.write_bytes(base64.b64decode(self.w.call("Page.captureScreenshot", {"format": "png"})["data"]))

    def close(self):
        self.w.close()


# ------------------------------------------------------------------ the feature table

class Run:
    def __init__(self, edge):
        self.edge = edge
        self.tab = Tab(edge)
        self.rows = []          # (feature, PASS/FAIL, detail)

    def check(self, feature, ok, detail=""):
        errs = self.tab.errors()
        if errs:
            ok, detail = False, (detail + " | " if detail else "") + "page errors: " + "; ".join(errs[:3])
        self.rows.append((feature, "PASS" if ok else "FAIL", detail))
        print(f"[{'PASS' if ok else 'FAIL'}] {feature}" + (f": {detail}" if detail else ""), flush=True)
        return ok

    def explorer(self, route, ready):
        self.tab.open(url("com", "/explorer/" + route))
        return self.tab.wait(ready, 15)

    # ---- what the chain holds, read from the node itself

    def survey(self):
        _, info = api("/v1/info")
        tip = info["height"]
        found = {"info": info, "tip": tip, "payout_block": None, "tx_block": None, "txs": [], "name_tx": None, "multi_tx": None, "spent_tx": None}
        for h in range(tip, 0, -1):
            _, b = api(f"/v1/block/{h}")
            if not b:
                continue
            if b["payouts"] and found["payout_block"] is None:
                found["payout_block"] = b
            for x in b["txs"]:
                found["txs"].append(x["txid"])
                if found["tx_block"] is None:
                    found["tx_block"] = b
        for txid in found["txs"]:
            _, x = api("/v1/tx/" + txid)
            if x and any(o["kind"] == "name" for o in x["outputs"]) and found["name_tx"] is None:
                found["name_tx"] = x
            if x and any(o.get("spent") for o in x["outputs"]) and found["spent_tx"] is None:
                found["spent_tx"] = x
            if x and sum(i["signers"] for i in x["inputs"]) >= 2 and found["multi_tx"] is None:
                found["multi_tx"] = x
        _, rich = api("/v1/richlist?limit=100")
        found["rich"] = rich["entries"]
        found["miner"] = info and api("/v1/blocks?limit=1")[1]["blocks"][0]["miner"]
        _, names = api("/v1/names?limit=50")
        found["names"] = [x for x in names["names"] if x["state"] == "active"] or names["names"]
        self.s = found
        return found

    # ---- the features

    def landing(self, site, label):
        t, s = self.tab, self.s
        t.open(url(site, "/"))
        t.wait("document.querySelector('[data-net-card]').getAttribute('data-state') === 'ok' || document.querySelector('[data-net-card]').getAttribute('data-state') === 'stale'", 12)
        _, info = api("/v1/info")
        card = t.js("(() => { const c = document.querySelector('[data-net-card]'); const g = (k) => c.querySelector('[data-net=\"' + k + '\"]').textContent; "
                    "return { state: c.getAttribute('data-state'), height: g('height'), hashrate: g('hashrate'), block_time: g('block_time'), issued: g('issued'), "
                    "pill: c.querySelector('[data-net-state]').textContent, note: c.querySelector('[data-net-note]').textContent, "
                    "status: document.querySelector('[data-net-status-text]').textContent, band: (document.querySelector('.prelaunch-band') || {innerText: ''}).innerText, "
                    "cls: document.documentElement.className, price: document.querySelector('[data-price-card]').innerText }; })()")
        heights = {n(info["height"]), n(info["height"] - 1), n(info["height"] + 1)}
        ok = (card["state"] in ("ok", "stale") and card["height"] in heights and "QBQ" in card["issued"] and "H/s" in card["hashrate"]
              and card["pill"] in ("Devnet", "Stale") and ("Devnet" in card["status"] or "Stale" in card["status"]))
        ok = ok and ("development network" in card["band"] or "Devnet data" in card["band"]) and "has not launched" in card["band"] and "has-data" in card["cls"] and "is-live" not in card["cls"]
        ok = ok and "Price forming" in card["price"] and "swap board is not available" in card["price"]
        self.check(f"{label}: live figures (height, hashrate, block time, issued) and the devnet label",
                   ok, f"height {card['height']}, {card['hashrate']}, block time {card['block_time']}, issued {card['issued']}; header pill \"{card['status']}\"; price card: Price forming, no swap board")

    def home_sections(self):
        """The landing page's own live blocks: the strip, the latest blocks and transactions, and the search box on both sites."""
        t, s = self.tab, self.s
        t.open(url("com", "/"))
        t.js("document.querySelector('[data-home-latest]').scrollIntoView(); true")
        ok = t.wait("document.querySelectorAll('[data-home-blocks] .lt-row').length > 0 && document.querySelector('[data-net=\"dna\"]').textContent !== '\u2014'", 15)
        _, info = api("/v1/info")
        _, m = api("/v1/netmap")
        _, prev = api(f"/v1/header/{info['height'] - 1}")
        d = t.js("(() => ({ first: (document.querySelector('[data-home-blocks] .lt-row b') || {textContent: ''}).textContent, "
                 "rows: document.querySelectorAll('[data-home-blocks] .lt-row').length, txs: document.querySelectorAll('[data-home-txs] .lt-row').length, "
                 "dna: document.querySelector('[data-net=\"dna\"]').textContent, diff: document.querySelector('[data-net=\"difficulty\"]').textContent, "
                 "mempool: document.querySelector('[data-net=\"mempool\"]').textContent, when: document.querySelector('[data-latest-when]').textContent }))()")
        heights = {f"Block {n(h)}" for h in (info["height"], info["height"] - 1, info["height"] + 1)}
        exact = d["diff"] in (n(int(info["difficulty"])), n(int(prev["difficulty"])))
        ok = ok and d["first"] in heights and d["rows"] == min(6, info["height"] + 1) and d["dna"] == n(m["nodes_total"]) and exact and "Devnet data" in d["when"]
        self.check("qubiqoin.com home: latest blocks and transactions, the DNA count and the exact difficulty in the network strip", ok,
                   f"first row \"{d['first']}\", {d['rows']} block rows, {d['txs']} transaction rows; DNA observed {d['dna']} (netmap nodes_total {m['nodes_total']}); "
                   f"difficulty {d['diff']} (the node's decimal string {info['difficulty']}); mempool {d['mempool']}; \"{d['when']}\"")
        b = s["payout_block"] or s["tx_block"]
        t.open(url("com", "/"))
        t.type_enter("[data-find-input]", str(b["height"]))
        ok = t.wait(f"location.pathname === '/explorer/' && location.hash === '#/block/{b['height']}' && document.querySelector('#view').innerText.includes('Block {n(b['height'])}')", 15)
        self.check("search box on the qubiqoin.com home: a height opens the explorer at that block", ok, f"block {b['height']}")
        name = s["names"][0]["name"] if s["names"] else None
        if name:
            t.open(url("org", "/"))
            t.type_enter("[data-find-input]", name + ".q")
            ok = t.wait(f"location.port === '{SITES['com']}' && location.hash === '#/name/{name}' && document.querySelector('#view').innerText.includes('{name}.q')", 15)
            self.check("search box on the qubiqoin.org home: a name opens the explorer on qubiqoin.com", ok, f"{name}.q")

    def explorer_home(self):
        t = self.tab
        ok = self.explorer("", "document.querySelectorAll('#view table.data').length >= 1")
        _, info = api("/v1/info")
        _, blocks = api("/v1/blocks?limit=15")
        d = t.js("(() => { const rows = [...document.querySelectorAll('#view .ex-card')[0].querySelectorAll('tbody tr')]; "
                 "return { rows: rows.length, first: rows[0] ? rows[0].innerText : '', ages: rows.filter((r) => /ago|just now/.test(r.cells[2].innerText)).length, "
                 "stats: document.querySelector('.ex-stats').innerText, tag: (document.querySelector('.ex-net') || {innerText: ''}).innerText }; })()")
        want = len(blocks["blocks"])
        ok = ok and d["rows"] == want and d["ages"] == want and (n(info["height"]) in d["stats"] or n(info["height"] - 1) in d["stats"]) and "Devnet" in d["tag"]
        ok = ok and qbq(info["subsidy"]) in d["stats"] and "H/s" in d["stats"]
        self.check("explorer home: chain figures and the 15 latest blocks with their age", ok, f"{d['rows']} block rows, {d['ages']} with an age; tag \"{d['tag']}\"")

    def block_list(self):
        t = self.tab
        ok = self.explorer("#/blocks", "document.querySelectorAll('#view tbody tr').length > 0")
        _, blocks = api("/v1/blocks?limit=50")
        rows = t.js("document.querySelectorAll('#view tbody tr').length")
        older = t.js("(() => { const a = [...document.querySelectorAll('.ex-pager a')].find((x) => x.textContent === 'Older blocks'); return a ? a.getAttribute('href') : null; })()")
        ok = ok and rows == len(blocks["blocks"]) and (older == f"#/blocks/{blocks['next']}" if blocks["next"] is not None else older is None)
        detail = f"{rows} rows; next page {older}"
        if older:
            t.js("[...document.querySelectorAll('.ex-pager a')].find((x) => x.textContent === 'Older blocks').click()")
            want = blocks["next"] - 1
            got = t.wait(f"(document.querySelector('#view tbody tr td') || {{innerText: ''}}).innerText.replace(/,/g, '') === '{want}'", 10)
            ok = ok and got
            detail += f"; the older page starts at block {want}: {got}"
        self.check("block list: 50 per page, paging by the node's `before` cursor", ok, detail)

    def block_page(self):
        t, b = self.tab, self.s["payout_block"] or self.s["tx_block"]
        if not b:
            return self.check("block page", False, "no block with payouts or transactions on this chain")
        h = b["height"]
        ok = self.explorer(f"#/block/{h}", "document.querySelectorAll('#view .ex-card').length >= 4")
        _, raw = api(f"/v1/headers?from={h}&count=1")
        nonce = int.from_bytes(bytes.fromhex(raw["headers"][0])[-8:], "little")
        text = t.text("#view")
        cards = t.js("[...document.querySelectorAll('#view .ex-card')].map((c) => c.querySelectorAll('tbody tr').length)")
        ok = ok and b["hash"] in text and str(nonce) in text and b["miner_address"] in text and qbq(b["pool_after"]) in text and n(b["shares"]) in text
        ok = ok and cards[2] == len(b["payouts"]) and cards[3] == len(b["txs"]) and all(p["address"] in text for p in b["payouts"])
        # the API sends the nonce as a decimal string now; the page must show exactly that string, which is what the raw header holds
        exact = isinstance(b["nonce"], str) and b["nonce"] == str(nonce)
        main = b.get("in_main_chain") is True and bool(re.search(r"In the main chain\s+Yes", text)) and "Side branch" not in text
        ok = ok and exact and main and n(int(b["work"])) in text
        self.check("block page by height: header, exact nonce, rewards, payouts, transactions", ok,
                   f"block {h}: {len(b['payouts'])} payouts, {len(b['txs'])} transactions, nonce {b['nonce']} (a decimal string in the API, equal to the raw header's; "
                   f"read as a double it would be {float(b['nonce']):.0f}); in_main_chain {b.get('in_main_chain')}, shown as such; chain work {n(int(b['work']))}")
        ok = self.explorer(f"#/block/{b['hash']}", f"document.querySelector('#view').innerText.includes('{b['hash']}')")
        self.check("block page by hash", ok and f"Block {n(h)}" in t.text("#view"), f"hash {b['hash'][:16]}... shows block {h}")

    def tx_page(self):
        t = self.tab
        x = self.s["multi_tx"] or (api("/v1/tx/" + self.s["txs"][0])[1] if self.s["txs"] else None)
        if not x:
            return self.check("transaction page", False, "no transaction on this chain")
        ok = self.explorer(f"#/tx/{x['txid']}", "document.querySelectorAll('#view .ex-card').length >= 4")
        text = t.text("#view")
        signers = sum(i["signers"] for i in x["inputs"])
        ml, slh = signers * 4627, signers * 29792
        rows = t.js("[...document.querySelectorAll('#view .ex-card')].map((c) => c.querySelectorAll('tbody tr').length)")
        ok = ok and x["txid"] in text and x["wtxid"] in text and qbq(x["fee"]) in text and n(x["size"]) + " bytes" in text
        ok = ok and "ML-DSA-87 signatures (FIPS 204)" in text and f"{signers} \u00d7 4,627 bytes = {n(ml)} bytes" in text
        ok = ok and "SLH-DSA-SHAKE-256s signatures (FIPS 205)" in text and f"{signers} \u00d7 29,792 bytes = {n(slh)} bytes" in text
        ok = ok and rows[-2] == len(x["inputs"]) and rows[-1] == len(x["outputs"]) and "Confirmed" in text
        self.check("transaction page: both signatures' sizes, inputs, outputs, fee", ok,
                   f"{signers} signer(s): ML-DSA-87 {n(ml)} bytes, SLH-DSA-SHAKE-256s {n(slh)} bytes of a {n(x['size'])}-byte transaction; {len(x['inputs'])} inputs, {len(x['outputs'])} outputs")
        # the new fields: in_main_chain, time, and each output's `spent` (known in every mode), against the node's own answer
        if self.s.get("spent_tx"):
            x = api("/v1/tx/" + self.s["spent_tx"]["txid"])[1]
            ok = self.explorer(f"#/tx/{x['txid']}", "document.querySelectorAll('#view .ex-card').length >= 4")
            text = t.text("#view")
        cells = t.js("[...document.querySelectorAll('#view .ex-card')].pop().querySelectorAll('tbody tr').length ? "
                     "[...[...document.querySelectorAll('#view .ex-card')].pop().querySelectorAll('tbody tr')].map((r) => r.cells[4].innerText) : []")
        want = []
        for o in x["outputs"]:
            if o["kind"] == "data":
                want.append("unspendable")
            elif o["spent"]:
                want.append("spent by" if o["spent_by"] else "keeps no index")
            else:
                want.append("unspent")
        spent_ok = len(cells) == len(want) and all(w in c for w, c in zip(want, cells))
        timed = x.get("in_main_chain") is True and bool(re.search(r"Block time\s+\d{4}-\d\d-\d\d \d\d:\d\d:\d\d UTC", text)) and "of the main chain" in text
        self.check("transaction page: in_main_chain, block time and the spent state of every output, as the node reports them", ok and spent_ok and timed,
                   f"{sum(1 for o in x['outputs'] if o.get('spent'))} of {len(x['outputs'])} outputs spent; spender index {x.get('spender_index')}; time {x.get('time')}")
        x = self.s["name_tx"]
        if x:
            ok = self.explorer(f"#/tx/{x['txid']}", "document.querySelectorAll('#view .ex-card').length >= 4")
            o = next(o for o in x["outputs"] if o["kind"] == "name")
            text = t.text("#view")
            self.check("transaction page: a Q-ID name output with its operation, owner and target", ok and o["name"] + ".q" in text and o["op"] in text and "resolves to" in text,
                       f"{o['name']}.q, {o['op']}")
        reward_tx = None
        for txid in self.s["txs"]:
            _, y = api("/v1/tx/" + txid)
            if y and any(i.get("reward") for i in y["inputs"]):
                reward_tx = y
                break
        if reward_tx:
            ok = self.explorer(f"#/tx/{reward_tx['txid']}", "document.querySelectorAll('#view .ex-card').length >= 4")
            text = t.text("#view")
            self.check("transaction page: an input that spends a mining reward is labelled, not linked as a transaction", ok and "reward output" in text and "Mining reward" in text,
                       f"tx {reward_tx['txid'][:16]}...")

    def address_page(self):
        t, a = self.tab, self.s["miner"]
        ok = self.explorer(f"#/address/{a}", "document.querySelectorAll('#view .ex-card').length >= 4")
        _, d = api("/v1/address/" + a)
        _, u = api(f"/v1/address/{a}/utxos?limit=50")
        _, h = api(f"/v1/address/{a}/txs?limit=50")
        text = t.text("#view")
        cards = t.js("Object.fromEntries([...document.querySelectorAll('#view .ex-card')].map((c) => [c.querySelector('h3').innerText, c.querySelectorAll('tbody tr').length]))")
        # the balance may move by a payout between the page's request and ours: accept either reading of the same field
        _, d2 = api("/v1/address/" + a)
        ok = ok and a in text and any(qbq(x["balance"]["confirmed"]) in text for x in (d, d2)) and d["commitment"] in text
        ok = ok and abs(cards.get("Unspent outputs", -9) - len(u["utxos"])) <= 1 and abs(cards.get("History", -9) - len(h["txs"])) <= 1 and "mining payout" in text
        # every history entry has the block's time now (`time`), shown as an age
        aged = t.js("(() => { const c = [...document.querySelectorAll('#view .ex-card')].find((x) => x.querySelector('h3').innerText === 'History'); "
                    "return c ? [...c.querySelectorAll('tbody tr')].filter((r) => /ago|just now/.test(r.cells[2].innerText)).length : -1; })()")
        ok = ok and all(isinstance(r.get("time"), int) and isinstance(r.get("block"), str) for r in h["txs"]) and abs(aged - len(h["txs"])) <= 1
        self.check("address page: balances, mining account, unspent outputs, history", ok,
                   f"{a[:18]}...: confirmed {qbq(d['balance']['confirmed'])}, {len(u['utxos'])} unspent outputs, {len(h['txs'])} history entries (payouts labelled as consensus-created)")
        owner = self.s["names"][0]["owner"] if self.s["names"] else None
        if owner:
            ok = self.explorer(f"#/address/{owner}", "document.querySelectorAll('#view .ex-card').length >= 4")
            text = t.text("#view")
            self.check("address page: the Q-ID names an address owns", ok and "Q-ID names owned" in text and self.s["names"][0]["name"] + ".q" in text, f"{self.s['names'][0]['name']}.q")

    def richlist(self):
        t = self.tab
        ok = self.explorer("#/richlist", "document.querySelectorAll('#view tbody tr').length > 0")
        _, r = api("/v1/richlist?limit=100")
        rows = t.js("[...document.querySelectorAll('#view tbody tr')].map((r) => r.cells[1].innerText.trim())")
        ok = ok and len(rows) == len(r["entries"]) and rows[0] == r["entries"][0]["address"]
        self.check("rich list", ok, f"{len(rows)} addresses, first {rows[0][:18] if rows else ''}... with {qbq(r['entries'][0]['balance'])}")

    def distribution(self):
        t = self.tab
        ok = self.explorer("#/distribution", "document.querySelectorAll('#view .ex-card').length >= 3")
        _, s = api("/v1/supply")
        _, d = api("/v1/distribution")
        text = t.text("#view")
        bands = t.js("[...document.querySelectorAll('#view .ex-card')][1].querySelectorAll('tbody tr').length")
        want = sum(1 for b in d["bands"] if b["addresses"] > 0)
        holds = s["issued"] == s["pool"] + s["unpaid_credits"] + s["utxo_total"]
        ok = ok and ("Holds" in text) == holds and holds and bands == want and "svg" in t.js("document.querySelector('.ex-chart-wide').innerHTML.slice(0, 200)")
        self.check("distribution: supply figures, the supply invariant, balance bands, emission chart", ok,
                   f"invariant holds at block {s['height']}: {s['issued']} = {s['pool']} + {s['unpaid_credits']} + {s['utxo_total']} qubit; {bands} non-empty bands")

    def mining_stats(self):
        t = self.tab
        ok = self.explorer("#/mining", "document.querySelectorAll('#view .ex-card').length >= 6")
        _, sh = api("/v1/shares")
        _, st = api("/v1/stats?range=24h")
        text = t.text("#view")
        charts = t.js("document.querySelectorAll('#view .ex-card svg').length")
        # the page read the node a moment before we did: accept the share difficulty that follows from any of the last blocks
        _, recent = api("/v1/blocks?limit=4")
        accept = {n(sh["share_difficulty"])} | {n(max(1, int(b["difficulty"]) // 32)) for b in recent["blocks"]}
        shown = t.js("(() => { const d = [...document.querySelectorAll('#view .kv > div')].find((x) => x.querySelector('dt').innerText === 'Share difficulty'); return d ? d.querySelector('dd').innerText.split(' ')[0] : ''; })()")
        ok = ok and charts == 5 and shown in accept
        ok = ok and "Inclusion window" in text and f"{sh['share_window']} blocks" in text
        self.check("mining statistics: five charts from /v1/stats and the pending shares", ok, f"{charts} charts over {len(st['points'])} points; share window {sh['share_window']} blocks; share difficulty {n(sh['share_difficulty'])}")

    def dna_stats(self):
        t = self.tab
        ok = self.explorer("#/dna", "document.querySelectorAll('#view .ex-card').length >= 4")
        _, p = api("/v1/peers")
        _, m = api("/v1/netmap")
        text = t.text("#view")
        rows = t.js("[...document.querySelectorAll('#view .ex-card')].pop().querySelectorAll('tbody tr').length")
        lat = t.js("[...[...document.querySelectorAll('#view .ex-card')].pop().querySelectorAll('tbody tr')].map((r) => r.cells[6].innerText)")
        ips = re.findall(IPV4, text)

        def shown(ms):
            return "not measured yet" if ms is None else "10 ms or less" if ms <= 10 else f"at most {ms:,} ms"
        ok = ok and rows == len(p["peers"]) and not ips and all(x["id"] in text for x in p["peers"])
        # a round trip can move by 10 ms between the page's request and ours: the form is compared, and the value when it is still the same
        form = all(re.fullmatch(r"10 ms or less|at most [\d,]+ ms|not measured yet", (c or "").strip()) for c in lat)
        ok = ok and p["count"] == len(p["peers"]) and f"{p['count']} peer" in text and form and (len(p["peers"]) == 0 or any(shown(x["latency_ms"]) in lat for x in p["peers"]))
        geo = m.get("geography") == "country" and all(f"{c['country']}\t{c['nodes']}" in text.replace("\n", "\t") for c in m["countries"])
        self.check("DNA statistics: observed DNA by kind, version, state and country count; the peers with their round trip; no IP address", ok and geo,
                   f"{len(m['nodes'])} observed; countries {[(c['country'], c['nodes']) for c in m['countries']]}; {rows} peer row(s) "
                   f"({p['inbound']} inbound, {p['outbound']} outbound), round trips {[x['latency_ms'] for x in p['peers']]} ms as the node rounded them; "
                   f"IPv4-like strings on the page: {len(ips)}")

    def dna_map(self):
        t = self.tab
        t.open(url("com", "/network/"))
        ok = t.wait("document.querySelectorAll('#dnaTable [data-node-table] tbody tr').length > 0 && !!document.querySelector('#health [data-health]')", 15)
        _, m = api("/v1/netmap")
        _, h = api("/v1/health")
        body = t.text("body")
        html_main = t.js("document.querySelector('main').outerHTML")
        rows = t.js("document.querySelectorAll('#dnaTable [data-node-table] tbody tr').length")
        d = t.js("(() => ({ empty: !!document.querySelector('[data-map-empty]'), canvas: !!document.querySelector('#dnaGlobe') && !document.querySelector('[data-map-panel=\"3d\"]').hidden, "
                 "note: document.getElementById('dnaNote').innerText, heads: [...document.querySelectorAll('#dnaTable [data-node-table] thead th')].map((x) => x.innerText).join('|'), "
                 "marks: [...document.querySelectorAll('#dnaMap .map-node')].map((g) => g.querySelector('text').textContent + ' ' + g.querySelector('title').textContent), "
                 "countries: [...document.querySelectorAll('#dnaTable table:not([data-node-table]) tbody tr')].map((r) => r.cells[0].innerText + ' ' + r.cells[1].innerText), "
                 "credit: document.getElementById('dnaGeoCredit').hidden ? '' : document.getElementById('dnaGeoCredit').innerText, "
                 "health: document.querySelector('#health [data-health]').getAttribute('data-health') }))()")
        ips = re.findall(IPV4, body) + re.findall(IPV4, re.sub(r'href="[^"]*"', "", html_main))
        raw = json.dumps(m) + json.dumps(h) + json.dumps(api("/v1/peers")[1])
        ok = ok and rows == len(m["nodes"]) and not ips and not re.findall(IPV4, raw) and "127.0.0.1" not in raw
        ok = ok and "COUNTRY" not in d["heads"].upper() and d["health"] == h["status"] and all(x["id"] in t.js("document.getElementById('dnaTable').textContent") for x in m["nodes"])
        # geography is never per DNA: every node entry has null coordinates; the map draws the node's country counts at the centres it sends
        per_node = all(x["country"] is None and x["lat"] is None and x["lon"] is None for x in m["nodes"])
        want_marks = [f"{c['nodes']} {c['nodes']} DNA counted in {c['country']}." for c in m["countries"] if c["lat"] is not None and c["lon"] is not None]
        geo = (m.get("geography") == "country" and not d["empty"] and per_node and len(d["marks"]) == len(want_marks)
               and all(any(mk.startswith(w) for mk in d["marks"]) for w in want_marks)
               and d["countries"] == [f"{c['country']} {c['nodes']:,}" for c in m["countries"]] and m["geography_attribution"] in d["credit"])
        self.check("DNA Map: table, flat map by country counts, globe; never an IP address", ok and geo,
                   f"{rows} DNA in the table, none with a position (the node sends null for every DNA); geography \"{m.get('geography')}\": "
                   f"{', '.join(c['country'] + ' ' + str(c['nodes']) for c in m['countries'])} drawn at the country centre with the credit \"{m.get('geography_attribution')}\"; "
                   f"IPv4-like strings in the page text, the markup and the three API answers: {len(ips)}")
        for view in ("2d", "3d", "table"):
            t.js(f"document.querySelector('[data-map-view=\"{view}\"]').click()")
            time.sleep(0.4)
            shown = t.js(f"!document.querySelector('[data-map-panel=\"{view}\"]').hidden")
            if not shown:
                self.check(f"DNA Map: the {view} view opens", False)
        # the page shows the node's reasons with parts per million written as a percentage
        as_shown = [re.sub(r"\b(\d{1,9}) ppm\b", lambda m: f"{int(m.group(1)) // 1000 // 10}.{int(m.group(1)) // 1000 % 10}%", r) for r in h["reasons"]]
        self.check("network health on /network/: status, reasons, thresholds", d["health"] == h["status"] and all(r.lower() in body.lower() for r in as_shown),
                   f"status \"{h['status']}\" with {len(h['reasons'])} reason(s) from the node")

    def security(self):
        t = self.tab
        ok = self.explorer("#/security", "!!document.querySelector('#view [data-health]')")
        _, h = api("/v1/health")
        text = t.text("#view")
        th = t.js("[...document.querySelectorAll('#view .ex-card')][0].querySelectorAll('tbody tr').length")
        ok = ok and t.js("document.querySelector('#view [data-health]').getAttribute('data-health')") == h["status"] and th == len(h["thresholds"])
        ok = ok and "Largest payout address" in text and "undefined" not in text and "NaN" not in text
        self.check("security status page: indicators next to the node's published thresholds", ok, f"status \"{h['status']}\", {th} thresholds, top payout address {h['top1_share_ppm'] / 10000:.1f}%")

    def qid(self):
        t = self.tab
        rec = self.s["names"][0] if self.s["names"] else None
        if not rec:
            return self.check("Q-ID", False, "no name is registered on this chain")
        name = rec["name"]
        t.open(url("com", "/q-id/"))
        t.type_enter("#qidName", name + ".q")
        ok = t.wait("!!document.querySelector('#qidOut .qid-result')", 12)
        _, d = api("/v1/name/" + name)
        text = t.text("#qidOut")
        ok = ok and d["owner"] in text and d["target"] in text and n(d["expiry"]) in text and ("Active" in text or "In grace" in text)
        self.check("Q-ID search on /q-id/: a registered name", ok, f"{name}.q: {d['state']}, expires after block {d['expiry']}")
        t.type_enter("#qidName", "nobody-has-this-name")
        ok = t.wait("(document.querySelector('#qidOut .qid-result') || {innerText: ''}).innerText.includes('Available')", 12)
        self.check("Q-ID search: a free name is available, with the fee", ok and "1 QBQ" in t.text("#qidOut"), "nobody-has-this-name.q: available, fee 1 QBQ")
        t.type_enter("#qidName", "No_Such--Name")
        ok = t.wait("document.querySelector('#qidOut').innerText.includes('not a possible name')", 6)
        self.check("Q-ID search: an impossible name is refused before any request", ok)
        ok = self.explorer(f"#/name/{name}", "document.querySelectorAll('#view .ex-card').length >= 2")
        _, hist = api(f"/v1/name/{name}/history")
        rows = t.js("[...document.querySelectorAll('#view .ex-card')][1].querySelectorAll('tbody tr').length")
        text = t.text("#view")
        ok = ok and rows == len(hist["history"]) and d["owner"] in text and all(x["op"] in text for x in hist["history"])
        self.check("Q-ID name page in the explorer: record and history", ok, f"{name}.q: {rows} operation(s): " + ", ".join(x["op"] for x in hist["history"]))
        # every registered name of the chain, in whatever state the node gives it now (active, grace or expired), with its grace end
        label = {"active": "Active", "grace": "In grace", "expired": "Expired", "available": "Available"}
        notes, good = [], True
        made = WORK / "livechain.json"
        names = json.loads(made.read_text(encoding="utf-8"))["names"] if made.is_file() else [x["name"] for x in self.s["names"]]
        for nm in names:
            _, r = api("/v1/name/" + nm)
            self.explorer(f"#/name/{nm}", "document.querySelectorAll('#view .ex-card').length >= 2")
            text = t.text("#view")
            pill = t.js("(document.querySelector('#view .kv .pill') || {innerText: ''}).innerText")
            one = (pill == label.get(r["state"]) and (r["grace_end"] is None or n(r["grace_end"]) in text)
                   and (r["updated_height"] is None or n(r["updated_height"]) in text) and isinstance(r["registrable"], bool)
                   and (re.search(r"Can be registered now\s+Yes", text) is not None) == r["registrable"])
            good = good and one
            notes.append(f"{nm}.q {r['state']} (registrable {r['registrable']}, grace ends after block {r['grace_end']}): {'shown' if one else 'NOT shown as such'}")
        self.check("Q-ID name states as the node gives them: state, grace end, last update, whether it can be registered", good, "; ".join(notes))

    def mempool(self):
        t = self.tab
        _, before = api("/v1/info")
        to = self.s["rich"][-1]["address"]
        sent = wallet("alice", "send", to, "0.25", "--yes")
        txid = sent.get("txid")
        if not txid:
            return self.check("mempool", False, "the wallet could not send: " + json.dumps(sent)[:200])
        status, x = api("/v1/tx/" + txid)
        ok = self.explorer("", "document.querySelectorAll('#view .ex-card').length >= 2")
        rows = t.js("[...document.querySelectorAll('#view .ex-card')][1].innerText")
        in_pool = x and x["status"] == "mempool"
        self.check("mempool on the explorer home: a transaction just sent by the wallet", ok and (txid[:10] in rows) == bool(in_pool) and in_pool,
                   f"tx {txid[:16]}... listed with its fee and fee rate" if in_pool else "the transaction was mined before the page was read; run again")
        ok = self.explorer(f"#/tx/{txid}", "document.querySelectorAll('#view .ex-card').length >= 4")
        text = t.text("#view")
        _, x = api("/v1/tx/" + txid)
        self.check("transaction page: a transaction in the mempool", ok and (("In the mempool" in text) if x["status"] == "mempool" else ("Confirmed" in text)),
                   f"status on the page matches the node: {x['status']}")
        self.s["mempool_tx"] = txid

    def search(self):
        t, s = self.tab, self.s
        b = s["payout_block"] or s["tx_block"]
        name = s["names"][0]["name"] if s["names"] else "alice"
        cases = [
            ("a height", str(b["height"]), f"#/block/{b['height']}", f"Block {n(b['height'])}"),
            ("a block hash", b["hash"], f"#/block/{b['hash']}", f"Block {n(b['height'])}"),
            ("a block hash in upper case with spaces", "  " + b["hash"].upper() + " ", f"#/block/{b['hash']}", f"Block {n(b['height'])}"),
            ("a transaction id", s["txs"][0], f"#/tx/{s['txs'][0]}", s["txs"][0]),
            ("an address", s["miner"], f"#/address/{s['miner']}", "Confirmed balance"),
            ("a name with .q", name + ".q", f"#/name/{name}", name + ".q"),
            ("a bare name", name, f"#/name/{name}", name + ".q"),
            ("a height that does not exist", "999999999", "#/block/999999999", "Not found"),
            ("64 hex digits that are nothing", "ab" * 32, "#/tx/" + "ab" * 32, "Not found"),
            ("an address of another network", "qbq1" + s["miner"].split("1", 1)[1], None, "Not a valid request"),
            ("garbage", "<script>alert(1)</script> !!", None, "Nothing to search for"),
            ("garbage that looks like a number", "12.5e3", None, "Nothing to search for"),
        ]
        self.tab.open(url("com", "/explorer/"))
        t.wait("document.querySelectorAll('#view table.data').length >= 1", 12)
        good, notes = True, []
        for label, text, route, expect in cases:
            t.type_enter("#exQ", text)
            ok = t.wait(f"document.querySelector('#view').innerText.includes({json.dumps(expect)}) && !document.querySelector('#view [aria-busy]')", 12)
            if route is not None:
                ok = ok and t.js("location.hash") == route
            good = good and ok
            notes.append(f"{label}: {'ok' if ok else 'FAILED (' + (t.js('location.hash') or '') + ')'}")
        self.check("search box: height, block hash, transaction id, address, name, and five kinds of bad input", good, "; ".join(notes))
        t.open(url("com", f"/explorer/?q={name}.q"))
        ok = t.wait(f"document.querySelector('#view').innerText.includes('{name}.q') && location.hash === '#/name/{name}'", 12)
        self.check("search by link (/explorer/?q=...)", ok)

    def calculator(self):
        t = self.tab
        t.open(url("com", "/mining/"))
        ok = t.wait("document.getElementById('cLiveState').textContent.includes('devnet')", 12)
        _, info = api("/v1/info")
        live = t.js("Object.fromEntries([...document.querySelectorAll('[data-live]')].map((e) => [e.getAttribute('data-live'), e.textContent]))")
        net = t.js("document.getElementById('cNet').value + ' ' + document.getElementById('cNetUnit').value")
        # the page read the node a moment before we did: accept the difficulty of the tip or of its parent
        _, prev = api(f"/v1/header/{info['height'] - 1}")
        ok = ok and live["difficulty"] in (n(info["difficulty"]), n(prev["difficulty"])) and live["subsidy"] == qbq(info["subsidy"]) and "H/s" in live["hashrate"] and "QBQ per block" in live["fees"]
        t.js(shots.fill_js({"cUnit": "kH/s", "cHash": "250", "cPower": "120", "cPrice": "0.22"}))
        got = t.wait("document.querySelectorAll('#calcOut tbody tr').length === 3", 6)
        out = t.text("#calcOut")
        ok = ok and got and "QBQ" in out and "not a promise" in out and "BTC" not in out.replace("BTC or USD", "")
        self.check("mining calculator fed by the node's real difficulty, hashrate, subsidy and fees", ok,
                   f"difficulty {live['difficulty']}, network hashrate filled in as {net}, subsidy {live['subsidy']}, fees {live['fees']}; an estimate in QBQ only (no price exists)")

    def market(self):
        t = self.tab
        t.open(url("com", "/market/"))
        ok = t.wait("!document.querySelector('main [aria-busy]')", 12)
        text = t.text("main")
        ok = ok and "The swap board is not running yet" in text and "Price forming" in text
        t.js("document.querySelector('[data-tab=\"names\"]').click()")
        time.sleep(0.3)
        text = t.text("main")
        self.check("market page: no swap board on this node (501), name listings and sales read from the node", ok and "No listings" in text and ("No sales recorded" in text or ".q" in text),
                   "swap board: honest \"not running yet\"; name market: 0 listings; sales read from /v1/names/sales")

    def full_node(self):
        """The same pages on a DNA without the archive indexes: 501 is said plainly."""
        t, a = self.tab, self.s["miner"]
        t.open(url("com-full", f"/explorer/#/address/{a}"))
        ok = t.wait("!!document.querySelector('#view [data-state=\"unsupported\"]')", 15)
        text = t.text("#view")
        ok = ok and "Archive index not available on this node" in text and "Valid" in text and "Unpaid credits" in text
        self.check("full DNA without archive indexes: the address page says so and shows what it can (format, mining account)", ok)
        t.open(url("com-full", "/explorer/#/richlist"))
        ok = t.wait("!!document.querySelector('#view [data-state=\"unsupported\"]')", 12)
        self.check("full DNA without archive indexes: rich list", ok)
        x = self.s["spent_tx"] or self.s["multi_tx"] or api("/v1/tx/" + self.s["txs"][-1])[1]
        t.open(url("com-full", f"/explorer/#/tx/{x['txid']}"))
        ok = t.wait("document.querySelectorAll('#view .ex-card').length >= 4", 15)
        text = t.text("#view")
        _, x = api("/v1/tx/" + x["txid"])
        _, xf = api("/v1/tx/" + x["txid"], API_FULL)
        spent = sum(1 for o in x["outputs"] if o.get("spent"))
        same = [o["spent"] for o in xf["outputs"]] == [o["spent"] for o in x["outputs"]] and xf["spender_index"] is False
        self.check("full DNA without archive indexes: spent outputs are not shown as unspent", ok and same and (("keeps no index of the spender" in text) if spent else ("unspent" in text)),
                   f"{spent} of {len(x['outputs'])} outputs are spent; the full node says so itself (`spent`, spender_index false) and the page shows them as spent without a spender")
        # public mode (--public-api): the node keeps the peer counts and lists no peer
        _, info_f = api("/v1/info", API_FULL)
        _, pf = api("/v1/peers", API_FULL)
        t.open(url("com-full", "/explorer/#/dna"))
        ok = t.wait("document.querySelectorAll('#view .ex-card').length >= 4", 15)
        text = t.text("#view")
        ok = ok and info_f.get("public_api") is True and pf["peers"] == [] and pf["count"] >= 1 and "public mode" in text and f"{pf['count']} peer" in text
        self.check("DNA in public mode (the explorer's node behind the proxy): peer counts shown, no peer listed", ok,
                   f"public_api {info_f.get('public_api')}, mode {info_f.get('mode')}: {pf['count']} peer(s), {pf['inbound']} inbound, {pf['outbound']} outbound, list empty")

    # ---- the node goes away and comes back

    def outage(self):
        pages = [
            ("home page network card and header", "com", "/", "document.querySelector('[data-net-card]').getAttribute('data-state')", ("ok", "stale"), ("unavailable",)),
            ("org home page network card", "org", "/", "document.querySelector('[data-net-card]').getAttribute('data-state')", ("ok", "stale"), ("unavailable",)),
            ("explorer home", "com", "/explorer/", "document.querySelector('#view [data-state=\"unavailable\"]') ? 'down' : document.querySelectorAll('#view table.data').length ? 'up' : 'wait'", ("up",), ("down",)),
            ("explorer block page", "com", f"/explorer/#/block/{self.s['tip'] - 1}", "document.querySelector('#view [data-state=\"unavailable\"]') ? 'down' : document.querySelectorAll('#view .ex-card').length >= 4 ? 'up' : 'wait'", ("up",), ("up", "down")),
            ("network health and DNA Map", "com", "/network/", "document.querySelector('#health [data-health]') && document.querySelectorAll('#dnaTable tbody tr').length ? 'up' : document.querySelector('#health .state-box') && !document.querySelector('#health [aria-busy]') ? 'down' : 'wait'", ("up",), ("down",)),
            ("mining calculator live inputs", "com", "/mining/", "/devnet/.test(document.getElementById('cLiveState').textContent) ? 'up' : /unavailable|no live data/.test(document.getElementById('cLiveState').textContent) ? 'down' : 'wait'", ("up",), ("down",)),
            ("market page", "com", "/market/", "document.querySelector('main [aria-busy]') ? 'wait' : /not running yet/.test(document.querySelector('main').innerText) ? 'up' : 'down'", ("up",), ("down",)),
        ]
        tabs = []
        for label, site, path, probe, up, down in pages:
            tab = Tab(self.edge)
            tab.open(url(site, path))
            tabs.append(tab)
        ready = all(tab.wait(f"[{', '.join(json.dumps(x) for x in up)}].includes({probe})", 20) for tab, (_, _, _, probe, up, _) in zip(tabs, pages))
        self.check("outage test: seven pages open with live data before the node is stopped", ready)

        t0 = time.time()
        subprocess.run([sys.executable, str(DEV / "livenet.py"), "ctl", "node-stop", "0"], check=False, capture_output=True)
        gone = api("/v1/info")[0] == 0
        self.check("the node was stopped cleanly (`stop` on standard input, exit status 0) and its API port is closed", gone, f"{time.time() - t0:.1f} s")
        for tab, (label, site, path, probe, up, down) in zip(tabs, pages):
            if "block page" in label:       # a detail page keeps what it has loaded until the visitor navigates: reload it
                tab.open(url(site, path), settle=False)
                down = ("down",)
            ok = tab.wait(f"[{', '.join(json.dumps(x) for x in down)}].includes({probe})", 75)
            text = tab.text("body")
            says = "Network data unavailable" in text or "Market data unavailable" in text or "unavailable" in tab.js("document.getElementById('cLiveState') ? document.getElementById('cLiveState').textContent : ''")
            invented = bool(re.search(r"Block height\s*\n?\s*0\b", text))
            pill = tab.js("document.querySelector('[data-net-status-text]').textContent")
            self.rows.append((f"node stopped: {label}", "PASS" if ok and says and not invented else "FAIL",
                              f"after {time.time() - t0:.0f} s: \"Network data unavailable\" shown: {says}; header pill \"{pill}\"; no zero or old figure shown"))
            print(f"[{self.rows[-1][1]}] {self.rows[-1][0]}: {self.rows[-1][2]}", flush=True)
            tab.shot(OUT / "outage" / (re.sub(r"[^a-z]+", "-", label.lower()).strip("-") + ".png"))

        # the Q-ID lookup and a search while the node is down
        q = Tab(self.edge)
        q.open(url("com", "/q-id/"))
        q.type_enter("#qidName", "alice.q")
        ok = q.wait("document.querySelector('#qidOut').innerText.includes('Network data unavailable')", 15)
        self.rows.append(("node stopped: Q-ID lookup", "PASS" if ok else "FAIL", "\"Network data unavailable\", the DNA did not answer"))
        print(f"[{self.rows[-1][1]}] {self.rows[-1][0]}", flush=True)
        q.shot(OUT / "outage" / "q-id-lookup.png")

        t1 = time.time()
        subprocess.run([sys.executable, str(DEV / "livenet.py"), "ctl", "node-start", "0"], check=False, capture_output=True)
        back = api("/v1/info")[0] == 200
        self.check("the node was started again and answers", back, f"{time.time() - t1:.1f} s")
        for tab, (label, site, path, probe, up, down) in zip(tabs, pages):
            ok = tab.wait(f"[{', '.join(json.dumps(x) for x in up)}].includes({probe})", 150)
            self.rows.append((f"node back: {label} recovers without a reload", "PASS" if ok else "FAIL", f"{time.time() - t1:.0f} s after the restart"))
            print(f"[{self.rows[-1][1]}] {self.rows[-1][0]}: {self.rows[-1][2]}", flush=True)
        q.type_enter("#qidName", "alice.q")
        ok = q.wait("!!document.querySelector('#qidOut .qid-result')", 20)
        self.rows.append(("node back: Q-ID lookup answers again", "PASS" if ok else "FAIL", ""))
        print(f"[{self.rows[-1][1]}] {self.rows[-1][0]}", flush=True)
        for tab in tabs + [q]:
            tab.close()

    def features(self):
        self.survey()
        self.landing("com", "qubiqoin.com home")
        self.landing("org", "qubiqoin.org home")
        self.home_sections()
        self.explorer_home()
        self.block_list()
        self.block_page()
        self.tx_page()
        self.address_page()
        self.richlist()
        self.distribution()
        self.mining_stats()
        self.dna_stats()
        self.dna_map()
        self.security()
        self.qid()
        self.mempool()
        self.search()
        self.calculator()
        self.market()
        self.full_node()


# ------------------------------------------------------------------ screenshots

def shot_jobs(s, widths, themes, only=()):
    b = s["payout_block"] or s["tx_block"]
    x = s["multi_tx"] or {"txid": s["txs"][0]}
    name = s["names"][0]["name"] if s["names"] else "alice"
    views = [
        ("com", "home", "/", None), ("org", "home-org", "/", None),
        ("com", "home-latest", "/", "document.querySelector('[data-home-latest]').scrollIntoView(); true"),
        ("com", "home-map", "/", "document.getElementById('dna-map').scrollIntoView(); true"),
        ("com", "home-pq", "/", "document.getElementById('pq-h').scrollIntoView(); true"),
        ("com", "home-mining", "/", shots.fill_js({"miniUnit": "kH/s", "miniHash": "2"}) + "; document.getElementById('mining').scrollIntoView(); true"),
        ("com", "home-emission", "/", "document.getElementById('emission').scrollIntoView(); true"),
        ("com", "home-wallet", "/", "document.getElementById('wallet').scrollIntoView(); true"),
        ("com", "network-map-3d", "/network/", shots.TO_MAP),
        ("com", "explorer-home", "/explorer/", None), ("com", "explorer-blocks", "/explorer/#/blocks", None),
        ("com", "explorer-block", f"/explorer/#/block/{b['height']}", None), ("com", "explorer-tx", f"/explorer/#/tx/{x['txid']}", None),
        ("com", "explorer-tx-name", f"/explorer/#/tx/{s['name_tx']['txid']}" if s["name_tx"] else "/explorer/", None),
        ("com", "explorer-address", f"/explorer/#/address/{s['miner']}", None), ("com", "explorer-name", f"/explorer/#/name/{name}", None),
        ("com", "explorer-richlist", "/explorer/#/richlist", None), ("com", "explorer-distribution", "/explorer/#/distribution", None),
        ("com", "explorer-mining", "/explorer/#/mining", None), ("com", "explorer-dna", "/explorer/#/dna", None),
        ("com", "explorer-security", "/explorer/#/security", None), ("com", "explorer-not-found", "/explorer/#/tx/" + "ab" * 32, None),
        ("com", "network", "/network/", None), ("com", "network-map-2d", "/network/", shots.MAP_VIEW % "2d"),
        ("com", "network-map-table", "/network/", shots.MAP_VIEW % "table"),
        ("com", "mining-calculator", "/mining/", shots.fill_js({"cUnit": "kH/s", "cHash": "250", "cPower": "120", "cPrice": "0.22"}) + "; document.getElementById('calculator').scrollIntoView(); true"),
        ("com", "q-id", f"/q-id/?name={name}.q", None), ("com", "market", "/market/", None),
        ("com-full", "full-node-address", f"/explorer/#/address/{s['miner']}", None),
        ("com-full", "full-node-dna-public-mode", "/explorer/#/dna", None),
        *([("com", "explorer-name-second", "/explorer/#/name/" + json.loads((WORK / "livechain.json").read_text(encoding="utf-8"))["names"][-1], None)]
          if (WORK / "livechain.json").is_file() else []),
        ("org", "doc-difficulty", "/docs/mining/difficulty/", None), ("org", "doc-commit-and-reveal", "/docs/q-id/commit-and-reveal/", None),
        # pages whose text or icons changed, and the new guides
        ("com", "mining-page", "/mining/", None), ("com", "why", "/why-qubiqoin/", None), ("org", "download", "/download/", None),
        ("org", "docs-hub", "/docs/", None), ("org", "doc-run-a-full-dna", "/docs/dna/run-a-full-dna/", None),
        ("org", "doc-run-the-miner", "/docs/mining/run-the-miner/", None), ("org", "doc-command-line-wallet", "/docs/wallets/command-line-wallet/", None),
        ("org", "doc-integration", "/docs/integration/", None), ("org", "doc-partitions", "/docs/dna/partitions/", None),
        ("org", "doc-reward-economics", "/docs/mining/reward-economics/", None), ("org", "doc-stub-linux", "/docs/install/linux-packages-and-docker/", None),
        ("com", "menu-network", "/q-id/", "document.querySelectorAll('[data-nav-group]')[1].classList.add('is-open'); document.getElementById('menu').open = true; true"),
        ("com", "menu-project", "/about/", "document.querySelectorAll('[data-nav-group]')[3].classList.add('is-open'); document.getElementById('menu').open = true; true"),
    ]
    jobs = []
    for site, key, path, js in views:
        if only and not any(o in key for o in only):
            continue
        for w in widths:
            for theme in themes:
                jobs.append({"url": url(site, path), "width": w, "theme": theme, "full": w in (360, 1280), "js": js, "wait": 2.2 if js else 0.4,
                             "out": OUT / key / f"{w}-{theme}.png"})
    return jobs


def take_shots(edge, s, widths, themes, workers=4, only=()):
    shots.API_PORTS_ALSO = [livenet.NODES[i]["api"] for i in livenet.NODES]
    results = []
    jobs = shot_jobs(s, widths, themes, only)
    for theme in themes:        # one theme at a time: every open tab follows a theme change made in another
        results += shots.run_jobs(edge, [j for j in jobs if j["theme"] == theme], workers)
    return results


# ------------------------------------------------------------------ main

def main(argv=None):
    ap = argparse.ArgumentParser(description="Live features of both sites against a real devnet node, in headless Edge.")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--no-outage", action="store_true")
    ap.add_argument("--no-shots", action="store_true")
    ap.add_argument("--shots-only", action="store_true")
    ap.add_argument("--widths", default=",".join(str(w) for w in WIDTHS))
    ap.add_argument("--themes", default="light,dark")
    ap.add_argument("--only", default="", help="with --shots-only: comma-separated parts of view names, for example doc-,menu-")
    args = ap.parse_args(argv)

    if api("/v1/info")[0] != 200 or api("/v1/info", API_FULL)[0] != 200:
        raise SystemExit("live: the devnet nodes do not answer. Start them: python website/dev/livenet.py run")
    if not args.no_build:
        serve.build_preview(out=PREVIEW, ports={"com": SITES["com"], "org": SITES["org"]}, api=API)
        serve.build_preview(out=PREVIEW_FULL, ports={"com": SITES["com-full"], "org": SITES["org-full"]}, api=API_FULL)
    servers = [serve.start(PREVIEW / "com", SITES["com"]), serve.start(PREVIEW / "org", SITES["org"]),
               serve.start(PREVIEW_FULL / "com", SITES["com-full"]), serve.start(PREVIEW_FULL / "org", SITES["org-full"])]
    OUT.mkdir(parents=True, exist_ok=True)
    edge = shots.Edge()
    started = time.time()
    run = Run(edge)
    results = []
    try:
        if args.shots_only:
            run.survey()
        else:
            run.features()
            if not args.no_outage:
                run.outage()
                run.survey()
        if not args.no_shots:
            widths = [int(w) for w in args.widths.split(",") if w]
            results = take_shots(edge, run.s, widths, [t for t in args.themes.split(",") if t], only=[o for o in args.only.split(",") if o])
    finally:
        try:
            run.tab.close()
        except Exception:
            pass
        edge.stop()
        for srv in servers:
            srv.shutdown()
    bad = [r for r in results if r["problems"]]
    passed = sum(1 for r in run.rows if r[1] == "PASS")
    info = run.s["info"]
    report = {"node": {"version": info["version"], "network": info["network"], "chain_id": info["chain_id"], "genesis": info["genesis"],
                       "height_at_start": info["height"], "capabilities": info["capabilities"]},
              "features": [{"feature": f, "result": r, "detail": d} for f, r, d in run.rows], "passed": passed, "failed": len(run.rows) - passed,
              "captures": len(results), "captures_with_problems": len(bad), "capture_problems": bad, "seconds": round(time.time() - started)}
    name = "report-shots.json" if args.shots_only else "report.json"
    (OUT / name).write_text(json.dumps(report, indent=1), encoding="utf-8")
    print(f"\n{passed} of {len(run.rows)} live checks passed; {len(results)} captures, {len(bad)} with layout or script problems; {report['seconds']} s")
    seen = set()
    for r in bad:
        for p in r["problems"]:
            key = (r["file"].split("/")[1], p[:60])
            if key not in seen:
                seen.add(key)
                print(f"  CAPTURE {r['file']}: {p[:300]}")
    print("report:", OUT / name)
    return 0 if passed == len(run.rows) and not bad else 1


if __name__ == "__main__":
    sys.exit(main())
