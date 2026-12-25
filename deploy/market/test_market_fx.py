"""Offline checks for the isolated collector. No price-provider connections."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location("fx", Path(__file__).with_name("qubiqoin-market-fx.py"))
fx = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fx)


class CollectorTests(unittest.TestCase):
    def test_provider_units_and_times(self):
        records = {
            "kraken": {"error": [], "result": {"XXBTZUSD": [["10000.01000", "1", fx.Decimal("987.9")]]}},
            "bitstamp": {"market_type": "SPOT", "last": "10000.01", "timestamp": "987"},
            "gemini": [{"exchange": "gemini", "price": "10000.01", "timestamp": 987, "timestampms": 987999}],
        }
        for source, data in records.items():
            self.assertEqual(fx.parse(source, data), {"source": source, "cents": 1000001, "at": 987})
        records["bitstamp"]["market_type"] = "PERPETUAL"
        records["gemini"][0]["timestampms"] = 988000
        records["kraken"]["error"] = ["unavailable"]
        for source, data in records.items():
            self.assertIsNone(fx.parse(source, data))

    def test_malformed_or_oversized_responses_fail_closed(self):
        with patch.object(fx.http.client, "HTTPSConnection") as conn:
            response = conn.return_value.getresponse.return_value
            response.status = 302
            self.assertIsNone(fx.fetch("gemini"))
            response.read.assert_not_called()
            response.status = 200
            for payload in [b"x" * (fx.LIMIT + 1), b"{", b"null", b"{}"]:
                response.read.return_value = payload
                self.assertIsNone(fx.fetch("gemini"))
                response.read.assert_called_with(fx.LIMIT + 1)

    def test_partial_refresh_does_not_renew_an_old_quote(self):
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "price.json"
            first = dict(source="bitstamp", cents=12345, at=990)
            second = dict(source="kraken", cents=12346, at=998)
            self.assertTrue(fx.publish(target, [first, None, second], 1000))
            self.assertFalse(fx.publish(target, [first, second], 1110))
            self.assertFalse(fx.publish(target, [first, second], 995))
            self.assertEqual(json.loads(target.read_text()), [first, second])
            self.assertTrue(fx.publish(target, [second, first], 1000))
            self.assertEqual(list(Path(tmp).iterdir()), [target])


if __name__ == "__main__":
    unittest.main()
