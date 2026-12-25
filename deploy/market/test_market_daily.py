"""Offline coverage for the BTC reference chart. No price-provider access."""
import importlib.util
import json
from pathlib import Path
import tempfile
import time
import unittest


spec = importlib.util.spec_from_file_location("daily", Path(__file__).with_name("qubiqoin-market-daily.py"))
daily = importlib.util.module_from_spec(spec)
spec.loader.exec_module(daily)


class DailyTest(unittest.TestCase):
    def test_day_cutoff_and_current_candle(self):
        t = 20100 * daily.DAY
        days = [t - i * daily.DAY for i in (30, 29, 1, 0)]
        k = {"error": [], "result": {"XXBTZUSD": [[d, "", "", "", "123.1"] for d in days]}}
        b = {"data": {"pair": "BTC/USD", "ohlc": [
            {"timestamp": str(d), "close": "123.10000000"} for d in days]}}
        expected = {days[1]: 12310, days[2]: 12310}
        self.assertEqual(daily.closes("kraken", k, t), expected)
        self.assertEqual(daily.closes("bitstamp", b, t), expected)
        b["data"]["ohlc"].append(b["data"]["ohlc"][1])
        self.assertEqual(daily.closes("bitstamp", b, t), {})
        k["result"]["XXBTZUSD"][2][4] = "NaN"
        self.assertEqual(daily.closes("kraken", k, t), {})

    def test_quorum_and_precision(self):
        self.assertEqual(daily.agree({1: 100, 2: 100, 3: 400, 4: 900}, {1: 102, 2: 103, 3: 401}),
                         [{"day": 1, "cents": 101}, {"day": 3, "cents": 401}])

    def test_atomic_cache(self):
        t = int(time.time())
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "daily.json"
            daily.update(target, t, lambda name, today: {today - daily.DAY: 100})
            old = json.loads(target.read_text())
            self.assertEqual(old[0]["cents"], 100)
            daily.update(target, t + 5, lambda *_: self.fail("too frequent"))
            daily.update(target, t + 7200, lambda *_: {})
            self.assertEqual(json.loads(target.read_text()), old)


if __name__ == "__main__":
    unittest.main()
