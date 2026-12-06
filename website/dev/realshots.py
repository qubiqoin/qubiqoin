"""Screenshots of a launched build against the REAL API, for review before a release.

    python website/dev/realshots.py                       into .local/site-1.0.2 at the repository root
    python website/dev/realshots.py --out DIR --no-pulse

Builds the sites with --launched into website/dev/dist/_real (links between the two sites on the local
ports, the API at 127.0.0.1:8787), serves them, and runs apiproxy.py on 127.0.0.1:8787: a read-only
pass-through to https://api.qubiqoin.com, because the public API answers only the sites' own origins.
Every figure in the pictures is what the real seed DNA answered at that moment. Then it captures the
landing pages, /network/ (the live map), the explorer's home and one real transaction with headless
Edge (shots.py), and, unless --no-pulse, waits for the next real block on the landing page and takes a
picture while its pulse runs. About forty requests to the API in all. Python standard library only.
"""
import argparse
import base64
import json
import pathlib
import sys
import time
import urllib.request

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
sys.path.insert(0, str(DEV))
sys.path.insert(0, str(WEBSITE))

import apiproxy          # noqa: E402
import serve             # noqa: E402
import shots             # noqa: E402

PREVIEW = DEV / "dist" / "_real"
DEFAULT_OUT = WEBSITE.parent / ".local" / "site-1.0.2"


def api(path):
    with urllib.request.urlopen(f"http://127.0.0.1:{shots.API_PORT}{path}", timeout=15) as r:
        return json.load(r)


def a_real_tx():
    """The newest transaction of the chain (a block with transactions among the latest 200), or None."""
    blocks = api("/v1/blocks?limit=200").get("blocks", [])
    for b in blocks:
        n = b["txs"] if isinstance(b["txs"], int) else len(b["txs"])
        if n:
            txs = api(f"/v1/block/{b['height']}").get("txs", [])
            if txs:
                return txs[0]["txid"]
    pool = api("/v1/mempool").get("txs", [])
    return pool[0]["txid"] if pool else None


def main(argv=None):
    ap = argparse.ArgumentParser(description="Screenshots of a launched build against the real API.")
    ap.add_argument("--out", default=str(DEFAULT_OUT))
    ap.add_argument("--no-pulse", action="store_true", help="do not wait for a real block to picture a pulse")
    ap.add_argument("--no-build", action="store_true")
    args = ap.parse_args(argv)
    out = pathlib.Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    for port in (shots.API_PORT, shots.PORTS["com"], shots.PORTS["org"]):
        if shots.port_open(port):
            raise SystemExit(f"realshots: port {port} is in use; stop what listens there first")
    if not args.no_build:
        serve.build_preview(out=PREVIEW, ports=shots.PORTS, extra=["--launched", "--seed-geo", "DE:51:9"])
    proxy = apiproxy.start(port=shots.API_PORT)
    servers = [serve.start(PREVIEW / "com", shots.PORTS["com"]), serve.start(PREVIEW / "org", shots.PORTS["org"])]
    shots.SHOTS = out
    edge = shots.Edge()
    results = []
    try:
        txid = a_real_tx()
        info = api("/v1/info")
        print(f"real API: {info.get('network')} at block {info.get('height')}; transaction for the explorer: {txid}", flush=True)
        jobs = []

        def job(name, site, path, width, theme, **extra):
            jobs.append({"url": shots.site_url(site) + path, "width": width, "theme": theme, "full": False,
                         "out": out / name / f"{width}-{theme}.png", **extra})

        for t in ("light", "dark"):
            job("com-home", "com", "/", 1280, t, wait=1.5, js="true")
            job("com-home", "com", "/", 390, t, js="document.getElementById('dna-map').scrollIntoView({ block: 'start' }); true", wait=1.0)
            job("network", "com", "/network/", 1280, t, js=shots.TO_MAP, wait=1.2)
            if txid:
                job("explorer-tx", "com", f"/explorer/#/tx/{txid}", 1280, t)
        job("org-home", "org", "/", 1280, "light", js="true", wait=1.5)
        job("org-home", "org", "/", 390, "dark", js="document.getElementById('dna-map').scrollIntoView({ block: 'start' }); true", wait=1.0)
        job("network", "com", "/network/", 390, "light", js=shots.TO_MAP, wait=1.2)
        job("explorer-home", "com", "/explorer/", 1280, "dark")
        if txid:
            job("explorer-tx", "com", f"/explorer/#/tx/{txid}", 390, "light")
        w = shots.Worker(edge)
        for j in jobs:
            r = w.capture(j)
            results.append(r)
            print(f"  {r['file']}" + (f"  PROBLEMS: {r['problems']}" if r["problems"] else ""), flush=True)
        if not args.no_pulse:
            # the landing page, until the heartbeat sees the next real block and its pulse runs (at most 4 minutes)
            j = {"url": shots.site_url("com") + "/", "width": 1280, "theme": "dark", "full": False, "out": out / "com-home-pulse" / "1280-dark.png",
                 "js": "document.getElementById('dna-map').scrollIntoView({ block: 'center' }); true"}
            w.capture(j)
            end, seen = time.time() + 240, False
            while time.time() < end:
                v = w.call("Runtime.evaluate", {"expression": "document.querySelectorAll('.pm-pulse').length", "returnByValue": True})
                if (v.get("result", {}).get("value") or 0) > 0:
                    time.sleep(0.45)
                    shot = w.call("Page.captureScreenshot", {"format": "png", "captureBeyondViewport": False})
                    j["out"].write_bytes(base64.b64decode(shot["data"]))
                    tick = w.call("Runtime.evaluate", {"expression": "document.querySelector('[data-pm-tick]').textContent", "returnByValue": True})
                    print(f"  {j['out'].relative_to(out)}  pulse pictured; {tick.get('result', {}).get('value')}", flush=True)
                    seen = True
                    break
                time.sleep(0.25)
            if not seen:
                print("  no new block within 4 minutes: the pulse picture shows the map waiting (the first capture)", flush=True)
        w.close()
    finally:
        edge.stop()
        proxy.shutdown()
        for s in servers:
            s.shutdown()
    bad = [r for r in results if r["problems"]]
    print(f"{len(results)} captures in {out}, {len(bad)} with problems")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
