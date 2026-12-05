"""Drives Microsoft Edge (headless) over the DevTools protocol, to look at the
real page of the real running wallet and to save screenshots of it.

The page is loaded from the wallet's own local server with the session token
in the URL fragment, exactly as the wallet's own window loads it. Everything
is done through the page: clicks on its buttons, text typed into its fields.
Nothing is injected into the wallet.
"""

import base64
import json
import os
import shutil
import subprocess
import tempfile
import time
import urllib.request

import websocket  # websocket-client

EDGE_CANDIDATES = [
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
]


def edge_path():
    for p in EDGE_CANDIDATES:
        if os.path.exists(p):
            return p
    raise RuntimeError("Microsoft Edge was not found")


class Browser:
    def __init__(self, port=42790, width=1280, height=860):
        self.port = port
        self.profile = tempfile.mkdtemp(prefix="qbq-shots-")
        self.proc = subprocess.Popen(
            [edge_path(), "--headless=new", f"--remote-debugging-port={port}", "--remote-allow-origins=*",
             f"--user-data-dir={self.profile}", f"--window-size={width},{height}", "--hide-scrollbars",
             "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--force-device-scale-factor=1",
             "about:blank"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.ws = None
        self.next_id = 0
        self.problems = []   # console errors, exceptions, CSP violations
        deadline = time.time() + 20
        target = None
        while time.time() < deadline and target is None:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=2) as r:
                    for t in json.loads(r.read().decode()):
                        if t.get("type") == "page":
                            target = t
                            break
            except Exception:
                time.sleep(0.2)
        if target is None:
            raise RuntimeError("Edge did not open its DevTools port")
        self.ws = websocket.create_connection(target["webSocketDebuggerUrl"], timeout=60, suppress_origin=True)
        for domain in ("Page", "Runtime", "Log"):
            self.cmd(domain + ".enable")
        self.size(width, height)

    def cmd(self, method, **params):
        self.next_id += 1
        mine = self.next_id
        self.ws.send(json.dumps({"id": mine, "method": method, "params": params}))
        while True:
            msg = json.loads(self.ws.recv())
            if msg.get("id") == mine:
                if "error" in msg:
                    raise RuntimeError(f"{method}: {msg['error']}")
                return msg.get("result", {})
            self._event(msg)

    def _event(self, msg):
        m = msg.get("method")
        p = msg.get("params", {})
        if m == "Runtime.exceptionThrown":
            d = p.get("exceptionDetails", {})
            self.problems.append("exception: " + str(d.get("exception", {}).get("description") or d.get("text")))
        elif m == "Log.entryAdded":
            e = p.get("entry", {})
            if e.get("level") in ("error", "warning"):
                self.problems.append(f"{e.get('level')}: {e.get('text')} ({e.get('url', '')})")
        elif m == "Runtime.consoleAPICalled" and p.get("type") in ("error", "warning"):
            self.problems.append("console: " + " ".join(str(a.get("value", a.get("description", ""))) for a in p.get("args", [])))

    def size(self, width, height):
        self.cmd("Emulation.setDeviceMetricsOverride", width=width, height=height, deviceScaleFactor=1, mobile=False)

    def open(self, url):
        self.cmd("Page.navigate", url=url)
        time.sleep(0.6)

    def js(self, expression):
        r = self.cmd("Runtime.evaluate", expression=expression, awaitPromise=True, returnByValue=True)
        if "exceptionDetails" in r:
            raise RuntimeError("page script failed: " + json.dumps(r["exceptionDetails"])[:400])
        return r.get("result", {}).get("value")

    def wait(self, expression, timeout=30, what=None):
        start = time.time()
        while time.time() - start < timeout:
            try:
                if self.js(expression):
                    return True
            except RuntimeError:
                pass
            time.sleep(0.15)
        raise TimeoutError("page: timed out waiting for " + (what or expression))

    def click(self, selector):
        self.wait(f"!!document.querySelector({json.dumps(selector)})", what=selector)
        self.js(f"document.querySelector({json.dumps(selector)}).click()")

    def click_text(self, text, scope="button"):
        """Clicks the first visible element of `scope` whose text is exactly `text`."""
        expr = (f"(() => {{ const el = [...document.querySelectorAll({json.dumps(scope)})]"
                f".find(e => e.textContent.trim() === {json.dumps(text)} && e.offsetParent !== null && !e.disabled);"
                f" if (el) el.click(); return !!el; }})()")
        self.wait(expr, what="button " + text)

    def type(self, selector, text):
        """Puts text into a field the way typing does: value, then an input event."""
        self.wait(f"!!document.querySelector({json.dumps(selector)})", what=selector)
        self.js(f"(() => {{ const el = document.querySelector({json.dumps(selector)}); el.focus(); el.value = {json.dumps(text)};"
                f" el.dispatchEvent(new Event('input', {{bubbles: true}})); el.dispatchEvent(new Event('change', {{bubbles: true}})); }})()")

    def settle(self, seconds=0.6):
        time.sleep(seconds)

    def shot(self, path):
        data = self.cmd("Page.captureScreenshot", format="png", captureBeyondViewport=False)["data"]
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(base64.b64decode(data))
        return os.path.getsize(path)

    def close(self):
        try:
            self.cmd("Browser.close")
        except Exception:
            pass
        try:
            self.ws.close()
        except Exception:
            pass
        try:
            self.proc.wait(timeout=10)
        except Exception:
            self.proc.kill()
        shutil.rmtree(self.profile, ignore_errors=True)
