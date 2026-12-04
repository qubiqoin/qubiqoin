"""Screenshots of every page of both sites, with layout checks, using headless Microsoft Edge.

    python website/dev/shots.py                  everything (about a thousand images, several minutes)
    python website/dev/shots.py --only home,mining --widths 390,1280
    python website/dev/shots.py --quick          the first-screen shots only, no full pages and no extras

What it does
  1. builds a local preview into website/dev/dist (API at the mock's address, links between the
     two sites pointing at the local ports), and a second one from an unsigned FIXTURE release
     manifest (defined below), so that the download page can be seen with files; that page
     says "Unverified preview" itself;
  2. serves both sites (serve.py) and drives ONE headless Edge over the DevTools protocol, so
     that a phone-sized viewport is really phone-sized (the --window-size switch of Edge cannot
     go below about 500 px on Windows);
  3. captures every page at widths 360, 390, 768, 1280 and 1920, in light and dark, for the
     scenarios "prelaunch" (the mock API is not running: connection refused) and "running"
     (the mock API serves its fixture chain). Plus: the explorer's views, every state of the
     price card, the scenarios fresh, stale, partial and prelaunch503, and the download page
     with the fixture manifest;
  4. checks each capture and writes website/dev/shots/report.json: horizontal overflow, a
     loader or skeleton that never went away, script errors and CSP violations, a missing or
     duplicated H1 and, on both landing pages at 390 x 844, whether the primary action and the
     price card are on the first screen.

Output: website/dev/shots/<scenario>/<site>/<page>/<width>-<theme>.png   the first screen
        website/dev/shots/<scenario>/<site>/<page>/<width>-<theme>.full.png   the whole page (widths 390 and 1280)
The folder is not tracked by git only if it is ignored; nothing here edits .gitignore.

Python standard library only (a minimal WebSocket client for the DevTools protocol is below).
"""
import argparse
import base64
import json
import os
import pathlib
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
sys.path.insert(0, str(DEV))
sys.path.insert(0, str(WEBSITE))

import mock_api          # noqa: E402
import pages as P        # noqa: E402
import release           # noqa: E402
import serve             # noqa: E402

SHOTS = DEV / "shots"
PREVIEW = DEV / "dist"
RELEASE_PREVIEW = PREVIEW / "_release"
FIXTURE_MANIFEST = PREVIEW / "_fixture" / "qubiqoin-devnet.manifest"

# FIXTURE. This is NOT a release: no QUBIQOIN release exists. It only lets the download page be seen in its
# "a release is published" state. The version, names, sizes and checksums are placeholders, the network is
# devnet, nothing is signed, and the page built from it says "Unverified preview" in red.
FIXTURE_RELEASE = {
    "network": "devnet", "version": "0.0.1-fixture", "min_supported": "0.0.1-fixture", "sequence": 1, "created": 1796342400,
    "mandatory": False, "notes_url": "https://github.com/qubiqoin/qubiqoin/releases/tag/v0.0.1-fixture",
    "assets": [
        {"platform": 1, "name": "QUBIQOIN-0.0.1-fixture-windows-x64-setup.exe", "length": 48_234_496, "sha256": "00" * 32, "sha3_256": "aa" * 32},
        {"platform": 2, "name": "QUBIQOIN-0.0.1-fixture-windows-x64-portable.zip", "length": 51_380_224, "sha256": "11" * 32, "sha3_256": "bb" * 32},
        {"platform": 3, "name": "qubiqoin_0.0.1-fixture_amd64.deb", "length": 44_040_192, "sha256": "22" * 32, "sha3_256": "cc" * 32},
        {"platform": 4, "name": "qubiqoin-0.0.1-fixture-linux-x64.tar.gz", "length": 46_137_344, "sha256": "33" * 32, "sha3_256": "dd" * 32},
        {"platform": 5, "name": "qubiqoin-0.0.1-fixture-hiveos-x64.tar.gz", "length": 9_437_184, "sha256": "44" * 32, "sha3_256": "ee" * 32},
    ],
}
API_PORT = 8787
PORTS = {"com": 8801, "org": 8802, "org-release": 8803}
VIEWPORTS = {360: 800, 390: 844, 768: 1024, 1280: 800, 1920: 1080}
FULL_WIDTHS = (390, 1280)
THEMES = ("light", "dark")
EDGE_PATHS = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
              "/usr/bin/microsoft-edge", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"]


# ------------------------------------------------------------------ DevTools protocol over a WebSocket

class CDP:
    """One DevTools connection. Not shared between threads: every worker opens its own."""

    def __init__(self, ws_url):
        assert ws_url.startswith("ws://")
        host_port, _, path = ws_url[5:].partition("/")
        host, _, port = host_port.partition(":")
        self.sock = socket.create_connection((host, int(port)), timeout=60)
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((f"GET /{path} HTTP/1.1\r\nHost: {host_port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                           f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("DevTools closed the connection during the handshake")
            head += chunk
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise RuntimeError("DevTools refused the WebSocket: " + head.decode(errors="replace")[:200])
        self.buf = head.split(b"\r\n\r\n", 1)[1]
        self.next_id = 0
        self.events = []

    def _read(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(1 << 16)
            if not chunk:
                raise RuntimeError("DevTools closed the connection")
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def _frame(self):
        b0, b1 = self._read(2)
        length = b1 & 127
        if length == 126:
            length = struct.unpack(">H", self._read(2))[0]
        elif length == 127:
            length = struct.unpack(">Q", self._read(8))[0]
        mask = self._read(4) if b1 & 128 else None
        data = self._read(length)
        if mask:
            data = bytes(c ^ mask[i % 4] for i, c in enumerate(data))
        return b0 & 128, b0 & 15, data

    def _send(self, opcode, payload):
        mask = os.urandom(4)
        n = len(payload)
        head = bytes([128 | opcode]) + (bytes([128 | n]) if n < 126 else bytes([128 | 126]) + struct.pack(">H", n) if n < 65536
                                         else bytes([128 | 127]) + struct.pack(">Q", n))
        self.sock.sendall(head + mask + bytes(c ^ mask[i % 4] for i, c in enumerate(payload)))

    def _message(self):
        parts = []
        while True:
            fin, opcode, data = self._frame()
            if opcode == 9:
                self._send(10, data)
                continue
            if opcode == 8:
                raise RuntimeError("DevTools closed the connection")
            if opcode in (0, 1, 2):
                parts.append(data)
                if fin:
                    return json.loads(b"".join(parts).decode("utf-8"))

    def call(self, method, params=None, session=None, timeout=60):
        self.next_id += 1
        msg = {"id": self.next_id, "method": method, "params": params or {}}
        if session:
            msg["sessionId"] = session
        self._send(1, json.dumps(msg).encode())
        self.sock.settimeout(timeout)
        while True:
            m = self._message()
            if m.get("id") == self.next_id:
                if "error" in m:
                    raise RuntimeError(f"{method}: {m['error'].get('message')}")
                return m.get("result", {})
            self.events.append(m)

    def wait_event(self, name, timeout):
        end = time.time() + timeout
        while True:
            for i, e in enumerate(self.events):
                if e.get("method") == name:
                    del self.events[i]
                    return e
            left = end - time.time()
            if left <= 0:
                return None
            self.sock.settimeout(left)
            try:
                self.events.append(self._message())
            except (socket.timeout, TimeoutError):
                return None

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


def find_edge():
    for p in EDGE_PATHS:
        if os.path.isfile(p):
            return p
    found = shutil.which("msedge") or shutil.which("microsoft-edge")
    if not found:
        raise SystemExit("shots: Microsoft Edge was not found")
    return found


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def port_open(port):
    with socket.socket() as s:
        s.settimeout(0.5)
        return s.connect_ex(("127.0.0.1", port)) == 0


class Edge:
    def __init__(self):
        self.port = free_port()
        self.profile = tempfile.mkdtemp(prefix="qbq-shots-")
        self.proc = subprocess.Popen([find_edge(), "--headless=new", f"--remote-debugging-port={self.port}", f"--user-data-dir={self.profile}",
                                      "--no-first-run", "--no-default-browser-check", "--disable-gpu", "--hide-scrollbars", "--mute-audio",
                                      "--disable-extensions", "--disable-sync", "--disable-background-networking", "--force-color-profile=srgb",
                                      "about:blank"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.time() + 30
        self.ws = None
        while time.time() < end:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/json/version", timeout=2) as r:
                    self.ws = json.load(r)["webSocketDebuggerUrl"]
                    break
            except Exception:
                time.sleep(0.3)
        if not self.ws:
            self.stop()
            raise SystemExit("shots: Edge did not open its DevTools port")

    def stop(self):
        try:
            self.proc.terminate()
            self.proc.wait(timeout=10)
        except Exception:
            self.proc.kill()
        shutil.rmtree(self.profile, ignore_errors=True)


# ------------------------------------------------------------------ one capture

AUDIT_JS = r"""(async () => {
  try { await document.fonts.ready; } catch (e) {}
  const de = document.documentElement, vw = window.innerWidth, vh = window.innerHeight;
  const wide = [];
  for (const el of document.querySelectorAll('body *')) {
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.right > vw + 1 && getComputedStyle(el).position !== 'fixed' && !el.closest('.table-wrap, .ex-tabs, .tabs, .code-block, .sr-only, .fx-bg, .menu-panel, svg')) {
      wide.push(el.tagName.toLowerCase() + (el.id ? '#' + el.id : '') + (el.className && el.className.baseVal === undefined ? '.' + String(el.className).trim().split(/\s+/).join('.') : '') + ' right=' + Math.round(r.right));
      if (wide.length >= 6) break;
    }
  }
  const box = (sel) => { const el = document.querySelector(sel); if (!el) return null; const r = el.getBoundingClientRect(); return { top: Math.round(r.top), bottom: Math.round(r.bottom) }; };
  const h1 = document.querySelectorAll('h1');
  return {
    scrollWidth: de.scrollWidth, innerWidth: vw, innerHeight: vh, pageHeight: Math.max(de.scrollHeight, document.body.scrollHeight),
    overflow: de.scrollWidth > vw + 1, wide,
    loading: de.classList.contains('qbq-loading') || !!document.querySelector('[data-qbq-loader="overlay"]'),
    busy: document.querySelectorAll('.skel, [aria-busy="true"]').length,
    h1: h1.length, h1Text: h1.length ? h1[0].textContent.trim().slice(0, 80) : '',
    theme: de.getAttribute('data-theme'), live: de.classList.contains('is-live'),
    preShown: [...document.querySelectorAll('.when-pre, [data-prelaunch]')].filter((e) => getComputedStyle(e).display !== 'none').length,
    liveShown: [...document.querySelectorAll('.when-live')].filter((e) => getComputedStyle(e).display !== 'none').length,
    saysPrelaunch: /has not launched|Pre-launch/.test(document.body.innerText),
    cta: box('.hero-cta .btn-primary'), price: box('[data-price-card]'), priceState: (document.querySelector('[data-price-card]') || { getAttribute() { return null; } }).getAttribute('data-state'),
    status: (document.querySelector('[data-net-status-text]') || {}).textContent || '',
  };
})()"""

SETTLE_JS = ("document.readyState === 'complete' && !document.documentElement.classList.contains('qbq-loading') && "
             "!document.querySelector('.skel, [aria-busy=\"true\"]')")


class Worker:
    def __init__(self, edge):
        self.cdp = CDP(edge.ws)
        self.target = self.cdp.call("Target.createTarget", {"url": "about:blank"})["targetId"]
        self.session = self.cdp.call("Target.attachToTarget", {"targetId": self.target, "flatten": True})["sessionId"]
        for domain in ("Page", "Runtime", "Log"):
            self.cdp.call(domain + ".enable", session=self.session)

    def call(self, method, params=None, timeout=60):
        return self.cdp.call(method, params, self.session, timeout)

    def capture(self, job):
        width, height = job["width"], VIEWPORTS[job["width"]]
        mobile = width <= 768
        self.cdp.events.clear()
        self.call("Emulation.setDeviceMetricsOverride", {"width": width, "height": height, "deviceScaleFactor": 1, "mobile": mobile})
        self.call("Emulation.setTouchEmulationEnabled", {"enabled": mobile})
        # ?theme= is the sites' own way to carry a theme between domains (shared/theme-carry.js)
        base, _, frag = job["url"].partition("#")
        url = base + ("&" if "?" in base else "?") + "theme=" + job["theme"] + ("#" + frag if frag else "")
        # a fresh document every time, also when only the fragment differs from the previous page
        self.call("Page.navigate", {"url": "about:blank"})
        self.cdp.wait_event("Page.loadEventFired", 10)
        self.cdp.events.clear()
        self.call("Page.navigate", {"url": url})
        self.cdp.wait_event("Page.loadEventFired", 20)
        settled, end = False, time.time() + 12
        while time.time() < end:
            r = self.call("Runtime.evaluate", {"expression": SETTLE_JS, "returnByValue": True})
            if r.get("result", {}).get("value") is True:
                settled = True
                break
            time.sleep(0.15)
        time.sleep(0.35)
        if job.get("js"):               # for example: type into the calculator before the picture is taken
            self.call("Runtime.evaluate", {"expression": job["js"], "returnByValue": True})
            time.sleep(0.4)
        audit = self.call("Runtime.evaluate", {"expression": AUDIT_JS, "returnByValue": True, "awaitPromise": True}).get("result", {}).get("value") or {}
        errors = []
        api = f"127.0.0.1:{API_PORT}"
        for e in self.cdp.events:
            if e.get("method") == "Runtime.exceptionThrown":
                d = e["params"]["exceptionDetails"]
                errors.append("exception: " + (d.get("exception", {}).get("description") or d.get("text", ""))[:300])
            elif e.get("method") == "Log.entryAdded":
                entry = e["params"]["entry"]
                text = entry.get("text", "")
                # an API that does not answer, or answers 4xx/5xx, is what several scenarios are about
                expected = api in (entry.get("url") or "") or api in text
                if entry.get("level") == "error" and not expected:
                    errors.append(f"{entry.get('source')}: {text[:300]} {entry.get('url') or ''}")
            elif e.get("method") == "Runtime.consoleAPICalled" and e["params"].get("type") == "error":
                errors.append("console.error: " + " ".join(str(a.get("value", a.get("description", ""))) for a in e["params"].get("args", []))[:300])
        out = job["out"]
        out.parent.mkdir(parents=True, exist_ok=True)
        shot = self.call("Page.captureScreenshot", {"format": "png", "captureBeyondViewport": False})
        out.write_bytes(base64.b64decode(shot["data"]))
        if job.get("full"):
            # from the top: a page opened at an anchor is scrolled, and a sticky header would be drawn mid-page
            self.call("Runtime.evaluate", {"expression": "window.scrollTo(0, 0)", "returnByValue": True})
            time.sleep(0.15)
            page_h = min(int(audit.get("pageHeight") or height), 12000)
            full = self.call("Page.captureScreenshot", {"format": "png", "captureBeyondViewport": True,
                                                        "clip": {"x": 0, "y": 0, "width": width, "height": page_h, "scale": 1}}, timeout=120)
            out.with_suffix(".full.png").write_bytes(base64.b64decode(full["data"]))
        problems = []
        if not settled:
            problems.append("did not settle: a loader or skeleton stayed (" + str(audit.get("busy")) + " busy elements)")
        if audit.get("overflow"):
            problems.append(f"horizontal overflow: page is {audit.get('scrollWidth')} px wide in a {audit.get('innerWidth')} px viewport")
        if audit.get("wide"):
            problems.append("elements past the right edge: " + "; ".join(audit["wide"]))
        if audit.get("h1") != 1:
            problems.append(f"{audit.get('h1')} H1 elements")
        if audit.get("theme") != job["theme"]:
            problems.append(f"theme is {audit.get('theme')}, wanted {job['theme']}")
        if audit.get("innerWidth") != width:
            problems.append(f"viewport is {audit.get('innerWidth')} px, wanted {width}")
        if job.get("landing") and width == 390:
            for name, key in (("primary action", "cta"), ("price card", "price")):
                b = audit.get(key)
                if not b:
                    problems.append(name + " not found on the landing page")
                elif b["bottom"] > height:
                    problems.append(f"{name} ends at {b['bottom']} px, below the first screen ({height} px)")
        if job.get("expect_live") is not None and bool(audit.get("live")) != job["expect_live"]:
            problems.append("live data " + ("expected but the page shows none" if job["expect_live"] else "shown although the API should not answer"))
        if job.get("expect_live") is True and (audit.get("preShown") or audit.get("saysPrelaunch")):
            problems.append(f"the page still says pre-launch although the API answers ({audit.get('preShown')} pre-launch blocks shown)")
        if job.get("expect_live") is False and (audit.get("liveShown") or not audit.get("saysPrelaunch")):
            problems.append(f"pre-launch is not stated, or launched text is shown, although the API does not answer ({audit.get('liveShown')} launched blocks shown)")
        problems += errors
        return {"file": str(out.relative_to(SHOTS)).replace("\\", "/"), "url": url, "width": width, "theme": job["theme"], "problems": problems,
                "status": audit.get("status"), "priceState": audit.get("priceState"), "pageHeight": audit.get("pageHeight"),
                "cta": audit.get("cta"), "price": audit.get("price")}

    def close(self):
        try:
            self.cdp.call("Target.closeTarget", {"targetId": self.target})
        except Exception:
            pass
        self.cdp.close()


def run_jobs(edge, jobs, workers):
    """Runs the jobs on `workers` tabs. Returns the result records in job order."""
    if not jobs:
        return []
    local = threading.local()
    made = []
    lock = threading.Lock()

    def one(job):
        if not hasattr(local, "w"):
            local.w = Worker(edge)
            with lock:
                made.append(local.w)
        for attempt in (1, 2):
            try:
                return local.w.capture(job)
            except Exception as e:      # a lost tab: open a new one and try once more
                if attempt == 2:
                    return {"file": str(job["out"].relative_to(SHOTS)).replace("\\", "/"), "url": job["url"], "width": job["width"],
                            "theme": job["theme"], "problems": ["capture failed: " + repr(e)[:300]]}
                try:
                    local.w.close()
                except Exception:
                    pass
                local.w = Worker(edge)
                with lock:
                    made.append(local.w)

    with ThreadPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(one, jobs))
    for w in made:
        w.close()
    return results


# ------------------------------------------------------------------ what to capture

def site_url(site):
    return f"http://127.0.0.1:{PORTS[site]}"


def page_jobs(scenario, widths, themes, only, full, expect_live):
    jobs = []
    for p in P.PAGES:
        if only and p["key"] not in only:
            continue
        for w in widths:
            for t in themes:
                jobs.append({"url": site_url(p["site"]) + p["path"], "width": w, "theme": t, "landing": p["key"] == "home",
                             "full": full and w in FULL_WIDTHS, "expect_live": None if p["hidden"] else expect_live,
                             "out": SHOTS / scenario / p["site"] / p["key"] / f"{w}-{t}.png"})
    return jobs


def route_jobs(scenario, routes, widths, themes, full, site="com", page="explorer", js=None):
    jobs = []
    for name, path in routes:
        for w in widths:
            for t in themes:
                jobs.append({"url": site_url(site) + path, "width": w, "theme": t, "full": full and w in FULL_WIDTHS, "js": js,
                             "out": SHOTS / scenario / site.split("-")[0] / f"{page}~{name}" / f"{w}-{t}.png"})
    return jobs


def fill_js(values):
    """JavaScript that types the given values into fields by id, as a visitor would."""
    return "(() => {" + "".join(
        f"{{ const el = document.getElementById({json.dumps(k)}); if (el) {{ el.value = {json.dumps(v)}; "
        "el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); } }"
        for k, v in values.items()) + "return true; })()"


CALC_LIVE = fill_js({"cUnit": "kH/s", "cHash": "1.5", "cPower": "180", "cPrice": "0.22"})
CALC_MANUAL = fill_js({"cUnit": "kH/s", "cHash": "1.5", "cPower": "180", "cPrice": "0.22", "cNetUnit": "kH/s", "cNet": "40"})
CALC_TINY = fill_js({"cUnit": "H/s", "cHash": "2", "cPower": "65", "cPrice": "0.22"})


def main(argv=None):
    ap = argparse.ArgumentParser(description="Screenshots and layout checks of both sites with headless Edge.")
    ap.add_argument("--only", default="", help="comma-separated page keys (see pages.py), for both sites")
    ap.add_argument("--widths", default=",".join(str(w) for w in VIEWPORTS))
    ap.add_argument("--themes", default=",".join(THEMES))
    ap.add_argument("--scenarios", default="prelaunch,running")
    ap.add_argument("--quick", action="store_true", help="first-screen shots of the pages only")
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--extras", action="store_true", help="with --only: also the explorer views, calculator, price-card states and other scenarios")
    ap.add_argument("--no-build", action="store_true", help="use the existing website/dev/dist")
    ap.add_argument("--keep", action="store_true", help="do not empty website/dev/shots first")
    args = ap.parse_args(argv)
    widths = [int(w) for w in args.widths.split(",") if w]
    for w in widths:
        if w not in VIEWPORTS:
            raise SystemExit(f"shots: width {w} is not one of {', '.join(str(x) for x in VIEWPORTS)}")
    themes = [t for t in args.themes.split(",") if t in THEMES]
    only = {k for k in args.only.split(",") if k}
    scenarios = [s for s in args.scenarios.split(",") if s]
    full = not args.quick
    extras = not args.quick and (not only or args.extras)

    if port_open(API_PORT):
        raise SystemExit(f"shots: something already listens on port {API_PORT}. Stop it: the prelaunch scenario needs that port closed.")
    if not args.no_build:
        serve.build_preview(out=PREVIEW, ports=PORTS)
        FIXTURE_MANIFEST.parent.mkdir(parents=True, exist_ok=True)
        FIXTURE_MANIFEST.write_bytes(release.encode(FIXTURE_RELEASE))
        serve.build_preview(out=RELEASE_PREVIEW, ports=PORTS, extra=["--release-manifest", str(FIXTURE_MANIFEST), "--allow-unverified-manifest"])
    SHOTS.mkdir(parents=True, exist_ok=True)
    if not args.keep:               # empty the folder, but leave the folder itself (a shell may be standing in it)
        for child in SHOTS.iterdir():
            if child.is_dir():
                shutil.rmtree(child, ignore_errors=True)
            else:
                child.unlink(missing_ok=True)

    servers = [serve.start(PREVIEW / "com", PORTS["com"]), serve.start(PREVIEW / "org", PORTS["org"])]
    if (RELEASE_PREVIEW / "org").is_dir():
        servers.append(serve.start(RELEASE_PREVIEW / "org", PORTS["org-release"]))
    edge = Edge()
    results, started = [], time.time()
    mock = None

    def phase(name, jobs):
        t0 = time.time()
        out = []
        # One theme at a time: the theme is stored per origin, and the design system's script
        # makes every open tab follow a change made in another tab.
        for theme in THEMES:
            out += run_jobs(edge, [j for j in jobs if j["theme"] == theme], args.workers)
        for r in out:
            r["phase"] = name
        results.extend(out)
        bad = sum(1 for r in out if r["problems"])
        print(f"  {name}: {len(out)} captures, {bad} with problems, {time.time() - t0:.0f} s", flush=True)

    try:
        if "prelaunch" in scenarios:
            print("scenario prelaunch (the mock API is not running)", flush=True)
            phase("prelaunch", page_jobs("prelaunch", widths, themes, only, full, expect_live=False))
            if extras:
                phase("prelaunch explorer", route_jobs("prelaunch", [("tx", "/explorer/#/tx/" + "ab" * 32), ("security", "/explorer/#/security")], (390, 1280), ("light",), False))
                phase("prelaunch calculator", route_jobs("prelaunch", [("filled", "/mining/")], (390, 1280), themes, True, page="mining", js=CALC_MANUAL))
                phase("prelaunch menu", route_jobs("prelaunch", [("menu-open", "/")], (360, 390, 768), themes, False, page="home",
                                                   js="document.getElementById('menu').open = true"))

        mock = mock_api.QuietServer(("127.0.0.1", API_PORT), mock_api.Handler)
        mock.scenario, mock.market, mock.delay, mock.verbose = "running", None, 0, False
        threading.Thread(target=mock.serve_forever, daemon=True).start()
        fx = mock_api.api_for("running").fixture()

        if "running" in scenarios:
            print("scenario running (fixture chain)", flush=True)
            phase("running", page_jobs("running", widths, themes, only, full, expect_live=True))
            if extras:
                routes = [("block", f"/explorer/#/block/{fx['block_with_txs']}"), ("tx-data", "/explorer/#/tx/" + fx["tx_data"]),
                          ("tx-name", "/explorer/#/tx/" + fx["tx_name"]), ("address", "/explorer/#/address/" + fx["address_miner"]),
                          ("name", "/explorer/#/name/alex"), ("name-available", "/explorer/#/name/" + fx["name_available"]),
                          ("richlist", "/explorer/#/richlist"), ("distribution", "/explorer/#/distribution"), ("mining", "/explorer/#/mining"),
                          ("dna", "/explorer/#/dna"), ("security", "/explorer/#/security"), ("not-found", "/explorer/#/tx/" + "00" * 32)]
                phase("running explorer", route_jobs("running", routes, widths, themes, full))
                phase("running calculator", route_jobs("running", [("filled", "/mining/")], (390, 1280), themes, True, page="mining", js=CALC_LIVE)
                      + route_jobs("running", [("tiny-miner", "/mining/")], (1280,), ("light",), True, page="mining", js=CALC_TINY))
                phase("running other", route_jobs("running", [("names", "/market/#names")], (390, 1280), themes, True, page="market")
                      + route_jobs("running", [("alex", "/q-id/?name=alex.q")], (390, 1280), themes, False, page="q-id"))

        if extras:
            print("price card states", flush=True)
            for state in mock_api.MARKETS:
                mock.market = state
                phase("market " + state, route_jobs("market-states", [(state, "/")], (390, 1280), ("light",), False, page="home")
                      + route_jobs("market-states", [(state, "/market/")], (1280,), ("light",), True, page="market")
                      + (route_jobs("market-states", [(state, "/mining/")], (1280,), ("light",), True, page="mining", js=CALC_LIVE) if state in ("low", "nofx", "stale") else []))
            mock.market = None
            for scenario in ("fresh", "stale", "partial", "prelaunch503"):
                mock.scenario = scenario
                print("scenario " + scenario, flush=True)
                jobs = route_jobs(scenario, [("home", "/")], (390, 1280), ("light",), True, page="home")
                jobs += route_jobs(scenario, [("page", "/network/")], (1280,), ("light",), True, page="network")
                jobs += route_jobs(scenario, [("home", "/explorer/"), ("security", "/explorer/#/security"), ("richlist", "/explorer/#/richlist"),
                                              ("name", "/explorer/#/name/alex")], (390, 1280), ("light",), True)
                if scenario == "partial":
                    jobs += route_jobs(scenario, [("address", "/explorer/#/address/" + fx["address_miner"]), ("distribution", "/explorer/#/distribution")], (390, 1280), ("light",), True)
                phase(scenario, jobs)
            mock.scenario = "running"
            if (RELEASE_PREVIEW / "org").is_dir():
                phase("release fixture", route_jobs("release-fixture", [("page", "/download/")], (390, 1280), themes, True, site="org-release", page="download"))
    finally:
        edge.stop()
        if mock:
            mock.shutdown()
        for s in servers:
            s.shutdown()

    bad = [r for r in results if r["problems"]]
    report = {"captures": len(results), "images": sum(1 for _ in SHOTS.rglob("*.png")), "with_problems": len(bad),
              "seconds": round(time.time() - started), "problems": bad, "results": results}
    (SHOTS / "report.json").write_text(json.dumps(report, indent=1), encoding="utf-8")
    print(f"\n{report['captures']} captures, {report['images']} images in {SHOTS}, {len(bad)} captures with problems, {report['seconds']} s")
    seen = set()
    for r in bad:
        for p in r["problems"]:
            key = (r["url"].split("?")[0].split("#")[0], p.split(":")[0])
            if key in seen:
                continue
            seen.add(key)
            print(f"  {r['file']}: {p}")
    print("report:", SHOTS / "report.json")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
