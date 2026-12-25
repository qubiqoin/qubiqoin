#!/usr/bin/env python3
"""Fetch public BTC/USD spot prices for the market service. No inbound requests."""
from concurrent.futures import ThreadPoolExecutor
from decimal import Decimal
import http.client
import json
import os
from pathlib import Path
import re
import tempfile
import time

TARGET = Path("/run/qubiqoin-market-fx/quote.json")
LIMIT = 16 * 1024
SOURCES = {
    "bitstamp": ("www.bitstamp.net", "/api/v2/ticker/btcusd/"),
    "kraken": ("api.kraken.com", "/0/public/Trades?pair=XBTUSD&count=1"),
    "gemini": ("api.gemini.com", "/v1/trades/btcusd?limit_trades=1"),
}


def parse(name, data):
    """Emit integer cents and the source timestamp. The relay checks agreement."""
    if name == "bitstamp":
        if data["market_type"] != "SPOT" or not re.fullmatch(r"[0-9]{1,10}", data["timestamp"]):
            return None
        price, at = data["last"], int(data["timestamp"])
    elif name == "kraken":
        if data["error"] != []:
            return None
        [trade] = data["result"]["XXBTZUSD"]
        if type(trade[2]) not in (int, Decimal) or not 0 < trade[2] < 10**10:
            return None
        price, at = trade[0], int(trade[2])
    elif name == "gemini":
        [trade] = data
        at = trade["timestamp"]
        if (trade["exchange"] != "gemini" or type(at) is not int
                or type(trade["timestampms"]) is not int or trade["timestampms"] // 1000 != at):
            return None
        price = trade["price"]
    else:
        return None
    if not isinstance(price, str) or not re.fullmatch(r"[0-9]{1,9}(?:\.[0-9]{1,2}0{0,6})?", price):
        return None
    cents = int(Decimal(price) * 100)
    if cents > 0 and 0 < at < 10**10:
        return {"source": name, "cents": cents, "at": at}
    return None


def fetch(name):
    host, path = SOURCES[name]
    # Verified HTTPS only, fixed paths, no redirects, no cookies, no proxy.
    conn = http.client.HTTPSConnection(host, timeout=5)
    try:
        conn.request("GET", path, headers={"Accept": "application/json", "User-Agent": "QCoin-Market/1"})
        response = conn.getresponse()
        if response.status != 200:
            return None
        payload = response.read(LIMIT + 1)
        if len(payload) > LIMIT:
            return None
        return parse(name, json.loads(payload, parse_float=Decimal))
    except (OSError, http.client.HTTPException, ValueError, KeyError, IndexError, TypeError,
            ArithmeticError, RecursionError):
        return None
    finally:
        conn.close()


def publish(target, values, now):
    recent = [v for v in values if v and 0 <= now - v["at"] < 120]
    # Leave the previous observations intact until their original expiration.
    if len(recent) < 2:
        return False
    tmp = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=target.parent, delete=False) as f:
            tmp = Path(f.name)
            json.dump(recent, f, separators=(",", ":"))
        tmp.chmod(0o644)
        os.replace(tmp, target)
    finally:
        if tmp is not None:
            tmp.unlink(missing_ok=True)
    return True


if __name__ == "__main__":
    with ThreadPoolExecutor(max_workers=len(SOURCES)) as pool:
        values = list(pool.map(fetch, SOURCES))
    if not publish(TARGET, values, int(time.time())):
        print("Fewer than two fresh BTC/USD observations. Keeping the existing timestamps.")
