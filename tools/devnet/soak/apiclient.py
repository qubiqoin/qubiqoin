#!/usr/bin/env python3
"""Continuous use of a node's public API, for the soak test.

Runs in its own container on a soak network, so the node sees it as a
remote client and applies its per-client rate limits. Two modes:

  apiclient.py normal --url http://node5:42334 --rate 4
      What an explorer or a light wallet does: a steady mix of reads
      (info, supply, headers, blocks, transactions, fee, mempool, names,
      peers, stats, health) at --rate requests a second, for ever. Every
      --report seconds one JSON line with the counts by endpoint and HTTP
      status, the latencies, and every answer that was not expected. In
      normal use no answer may be 429 (rate limited) or 5xx.
      It also checks, once per report, that the routes --public-api turns
      off answer 403 disabled_in_public_mode and that /v1/peers carries no
      address.

  apiclient.py burst --url http://node5:42334 --requests 1500 --threads 8
      A client that asks far more than its budget: GET /v1/info as fast as
      it can. Prints one JSON line with the counts by status. Some 429s are
      expected here; they show that the limit exists.

Every line written starts with "apiclient " and is one JSON object.
Standard library only.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import random
import sys
import threading
import time
import urllib.error
import urllib.request


def emit(event: str, **kw) -> None:
    kw = {"t": round(time.time(), 3), "event": event, **kw}
    print("apiclient " + json.dumps(kw, sort_keys=True), flush=True)


def get(url: str, method: str = "GET", body: bytes | None = None, timeout: float = 20.0):
    """(status, parsed body or None, seconds). Status 0: no HTTP answer."""
    t0 = time.time()
    req = urllib.request.Request(url, data=body, method=method)
    if body is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            data = r.read()
            status = r.status
    except urllib.error.HTTPError as e:
        data = e.read()
        status = e.code
    except (OSError, ValueError) as e:
        return 0, {"error": str(e)[:200]}, time.time() - t0
    try:
        parsed = json.loads(data.decode()) if data else None
    except ValueError:
        parsed = None
    return status, parsed, time.time() - t0


def pct(xs: list[float], p: float) -> float | None:
    if not xs:
        return None
    xs = sorted(xs)
    return round(xs[min(len(xs) - 1, int(p * len(xs)))] * 1000, 1)


class Normal:
    # (route label, expected statuses)
    def __init__(self, a):
        self.a = a
        self.base = a.url.rstrip("/")
        self.rng = random.Random(1)
        self.height = 0
        self.txids: list[str] = []
        self.lock = threading.Lock()
        self.reset()

    def reset(self):
        self.counts: dict[str, dict[str, int]] = {}
        self.lat: list[float] = []
        self.unexpected: list[str] = []
        self.totals = {"requests": 0, "429": 0, "5xx": 0, "no_answer": 0}

    def record(self, label: str, status: int, secs: float, ok: bool, detail: str = ""):
        c = self.counts.setdefault(label, {})
        c[str(status)] = c.get(str(status), 0) + 1
        self.lat.append(secs)
        self.totals["requests"] += 1
        if status == 429:
            self.totals["429"] += 1
        elif status >= 500 and not ok:
            self.totals["5xx"] += 1
        elif status == 0:
            self.totals["no_answer"] += 1
        if not ok and len(self.unexpected) < 20:
            self.unexpected.append(f"{label} -> {status} {detail}"[:240])

    def one(self):
        r = self.rng.random()
        h = self.height
        if r < 0.30 or h < 2:
            label, path, expect = "info", "/v1/info", {200}
        elif r < 0.40:
            label, path, expect = "supply", "/v1/supply", {200}
        elif r < 0.55:
            label, path, expect = "header", f"/v1/header/{self.rng.randrange(1, h)}", {200}
        elif r < 0.65:
            label, path, expect = "block", f"/v1/block/{self.rng.randrange(max(1, h - 50), h)}", {200}
        elif r < 0.72 and self.txids:
            label, path, expect = "tx", f"/v1/tx/{self.rng.choice(self.txids)}", {200, 404}
        elif r < 0.78:
            label, path, expect = "fee", "/v1/fee", {200}
        elif r < 0.83:
            label, path, expect = "mempool", "/v1/mempool", {200}
        elif r < 0.88:
            label, path, expect = "name", "/v1/name/soakpay", {200, 404}
        elif r < 0.92:
            label, path, expect = "peers", "/v1/peers", {200}
        elif r < 0.96:
            label, path, expect = "stats", "/v1/stats", {200}
        else:
            label, path, expect = "health", "/v1/health", {200, 503}
        status, body, secs = get(self.base + path)
        detail = json.dumps(body)[:160] if status not in expect else ""
        with self.lock:
            self.record(label, status, secs, status in expect, detail)
            if label == "info" and status == 200 and isinstance(body, dict):
                self.height = body.get("height", self.height)
            if label == "block" and status == 200 and isinstance(body, dict):
                for t in body.get("txs", [])[:5]:
                    tid = t.get("txid") if isinstance(t, dict) else t
                    if tid and tid not in self.txids:
                        self.txids.append(tid)
                self.txids = self.txids[-200:]

    def public_mode_checks(self) -> dict:
        out = {}
        s, b, _ = get(self.base + "/v1/node/self")
        out["node_self"] = s == 403 and isinstance(b, dict) and b.get("error", {}).get("code") == "disabled_in_public_mode"
        s, b, _ = get(self.base + "/v1/mining/template", method="POST", body=b"{}")
        out["mining_template"] = s == 403 and isinstance(b, dict) and b.get("error", {}).get("code") == "disabled_in_public_mode"
        s, b, _ = get(self.base + "/v1/peers")
        text = json.dumps(b)
        out["peers_without_addresses"] = s == 200 and "172." not in text and ":4233" not in text
        s, b, _ = get(self.base + "/v1/info")
        out["info_public_api_true"] = s == 200 and isinstance(b, dict) and b.get("public_api") is True
        return out

    def run(self):
        period = 1.0 / self.a.rate
        last = time.time()
        pool = concurrent.futures.ThreadPoolExecutor(max_workers=4)
        nxt = time.time()
        while True:
            now = time.time()
            if now < nxt:
                time.sleep(nxt - now)
            nxt += period
            if nxt < time.time() - 5:  # fell behind (the node was slow): do not burst to catch up
                nxt = time.time()
            pool.submit(self.one)
            if time.time() - last >= self.a.report:
                checks = self.public_mode_checks()
                with self.lock:
                    emit("report", seconds=round(time.time() - last, 1), totals=self.totals,
                         counts=self.counts, p50_ms=pct(self.lat, 0.5), p95_ms=pct(self.lat, 0.95),
                         max_ms=pct(self.lat, 1.0), unexpected=self.unexpected, height=self.height,
                         public_mode=checks)
                    self.reset()
                last = time.time()


def burst(a) -> int:
    base = a.url.rstrip("/")
    counts: dict[str, int] = {}
    lock = threading.Lock()
    t0 = time.time()

    def one(_):
        s, _, _ = get(base + "/v1/info", timeout=10)
        with lock:
            counts[str(s)] = counts.get(str(s), 0) + 1

    with concurrent.futures.ThreadPoolExecutor(max_workers=a.threads) as ex:
        list(ex.map(one, range(a.requests)))
    secs = time.time() - t0
    # The same client a little later, at a normal pace: its budget refills.
    time.sleep(a.recover)
    after: dict[str, int] = {}
    for _ in range(20):
        s, _, _ = get(base + "/v1/info")
        after[str(s)] = after.get(str(s), 0) + 1
        time.sleep(0.25)
    emit("burst", requests=a.requests, threads=a.threads, seconds=round(secs, 2),
         rate_per_s=round(a.requests / secs, 1), counts=counts, after_recover=after, recover_seconds=a.recover)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    n = sub.add_parser("normal")
    n.add_argument("--url", required=True)
    n.add_argument("--rate", type=float, default=4.0, help="requests a second")
    n.add_argument("--report", type=float, default=60.0, help="seconds between reports")
    b = sub.add_parser("burst")
    b.add_argument("--url", required=True)
    b.add_argument("--requests", type=int, default=1500)
    b.add_argument("--threads", type=int, default=8)
    b.add_argument("--recover", type=float, default=15.0)
    a = ap.parse_args()
    if a.cmd == "normal":
        Normal(a).run()
        return 0
    return burst(a)


if __name__ == "__main__":
    sys.exit(main())
