#!/usr/bin/env python3
"""Collect completed UTC closes for the website's separate BTC/USD chart."""
from concurrent.futures import ThreadPoolExecutor
from decimal import Decimal
import http.client
import json
import os
from pathlib import Path
import re
import tempfile
import time

DAY = 86400
OUT = Path("/run/qubiqoin-market-fx/daily.json")
LIMIT = 24 * 1024


def closes(name, data, today):
    if name == "kraken":
        if data["error"] != []:
            return {}
        rows = data["result"]["XXBTZUSD"]
    else:
        if name != "bitstamp" or data["data"]["pair"] != "BTC/USD":
            return {}
        rows = data["data"]["ohlc"]
    if not isinstance(rows, list) or len(rows) > 35:
        return {}
    result = {}
    for row in rows:
        if name == "kraken":
            day, price = row[0], row[4]
        else:
            if not re.fullmatch(r"[0-9]{10}", row["timestamp"]):
                return {}
            day, price = int(row["timestamp"]), row["close"]
        if type(day) is not int or day % DAY or day in result:
            return {}
        if not today - 29 * DAY <= day < today:
            continue
        if not isinstance(price, str) or not re.fullmatch(r"[0-9]{1,9}(?:\.[0-9]{1,2}0{0,6})?", price):
            return {}
        cents = int(Decimal(price) * 100)
        if 0 < cents < 100_000_000_000:
            result[day] = cents
    return result


def fetch(name, today):
    host, path = {
        "bitstamp": ("www.bitstamp.net", "/api/v2/ohlc/btcusd/?step=86400&limit=31&exclude_current_candle=true"),
        "kraken": ("api.kraken.com", f"/0/public/OHLC?pair=XBTUSD&interval=1440&since={today-31*DAY}"),
    }[name]
    conn = http.client.HTTPSConnection(host, timeout=5)
    try:
        conn.request("GET", path, headers={"Accept": "application/json", "User-Agent": "QCoin-Market/1"})
        response = conn.getresponse()
        if response.status != 200:
            return {}
        payload = response.read(LIMIT + 1)
        if len(payload) > LIMIT:
            return {}
        return closes(name, json.loads(payload), today)
    except (OSError, http.client.HTTPException, ValueError, KeyError, IndexError, TypeError,
            ArithmeticError, RecursionError):
        return {}
    finally:
        conn.close()


def agree(first, second):
    return [{"day": d, "cents": (first[d] + second[d] + 1) // 2}
            for d in sorted(first.keys() & second.keys())
            if max(first[d], second[d]) * 100 <= min(first[d], second[d]) * 102]


def update(target, now, read=fetch):
    today = now - now % DAY
    if target.is_file():
        last = int(target.stat().st_mtime)
        if today <= last <= now and now - last < 3600:
            return
    # Bound retries even if both providers are down. Separate from the spot quote.
    attempt = target.with_suffix(".attempt")
    if attempt.is_file() and 0 <= now - attempt.stat().st_mtime < 600:
        return
    attempt.touch()
    with ThreadPoolExecutor(max_workers=2) as pool:
        pair = list(pool.map(lambda site: read(site, today), ["kraken", "bitstamp"]))
    rows = agree(*pair)
    if not rows:
        return
    tmp = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="ascii", dir=target.parent, delete=False) as f:
            tmp = Path(f.name)
            json.dump(rows, f, separators=(",", ":"))
        tmp.chmod(0o644)
        os.replace(tmp, target)
    finally:
        if tmp:
            tmp.unlink(missing_ok=True)


if __name__ == "__main__":
    update(OUT, int(time.time()))
