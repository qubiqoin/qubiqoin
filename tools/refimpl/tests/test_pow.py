"""Section 8.3: epoch arithmetic, epoch seed and the little-endian target comparison.

KryptoHash itself is not implemented. Where ``docs/spec/vectors/kryptohash.json``
is present (it was produced by the upstream implementation, not by this
package), its epoch seeds and verify results are used as known answers for
``HP`` and for the little-endian reading of the hash.
"""

from __future__ import annotations

import json
from pathlib import Path

from qbqref.pow import epoch, epoch_seed, hash_as_integer, max_difficulty, meets_difficulty, share_target_difficulty

from .util import RefTestCase, hand_hp, le

KRYPTOHASH_VECTORS = Path(__file__).resolve().parents[3] / "docs" / "spec" / "vectors" / "kryptohash.json"


class Epoch(RefTestCase):
    def test_epoch(self) -> None:
        self.assertEqual(epoch(0), 0)
        self.assertEqual(epoch(16_383), 0)
        self.assertEqual(epoch(16_384), 1)
        self.assertEqual(epoch(32_767), 1)
        self.assertEqual(epoch(32_768), 2)
        self.assertEqual(epoch(2**64 - 1), (2**64 - 1) // 16_384)

    def test_epoch_seed_layout(self) -> None:
        seed = b"\x5a" * 32
        self.assertEqual(epoch_seed(seed, 3), hand_hp("KryptoHash/v1/epoch-seed", seed, le(3, 8)))
        self.assertNotEqual(epoch_seed(seed, 0), epoch_seed(seed, 1))


class Target(RefTestCase):
    def test_little_endian_reading(self) -> None:
        self.assertEqual(hash_as_integer(b"\x01" + bytes(31)), 1)
        self.assertEqual(hash_as_integer(bytes(31) + b"\x01"), 2**248)
        self.assertEqual(hash_as_integer(b"\xff" * 32), 2**256 - 1)

    def test_boundary(self) -> None:
        top = bytes(31) + b"\x01"  # 2^248
        self.assertTrue(meets_difficulty(top, 255))
        self.assertFalse(meets_difficulty(top, 256))  # 2^248 * 256 = 2^256 is not < 2^256
        self.assertEqual(max_difficulty(top), 255)
        low = b"\x01" + bytes(31)  # 1
        self.assertTrue(meets_difficulty(low, 2**128 - 1))
        self.assertEqual(max_difficulty(low), 2**128 - 1)
        self.assertTrue(meets_difficulty(bytes(32), 2**128 - 1))
        worst = b"\xff" * 32
        self.assertTrue(meets_difficulty(worst, 1))
        self.assertFalse(meets_difficulty(worst, 2))
        self.assertTrue(meets_difficulty(worst, 0))

    def test_share_target(self) -> None:
        self.assertEqual(share_target_difficulty(0), 1)
        self.assertEqual(share_target_difficulty(31), 1)
        self.assertEqual(share_target_difficulty(32), 1)
        self.assertEqual(share_target_difficulty(64), 2)
        self.assertEqual(share_target_difficulty(1_000_000), 31_250)


class UpstreamKnownAnswers(RefTestCase):
    """Cross-check against vectors computed by the upstream implementation."""

    def setUp(self) -> None:
        if not KRYPTOHASH_VECTORS.exists():
            self.skipTest("docs/spec/vectors/kryptohash.json is not present")
        self.doc = json.loads(KRYPTOHASH_VECTORS.read_text(encoding="utf-8"))

    def test_epoch_and_epoch_seed(self) -> None:
        self.assertEqual(self.doc["epoch_length"], 16_384)
        self.assertEqual(self.doc["epoch_seed_tag"], "KryptoHash/v1/epoch-seed")
        checked = 0
        for network in self.doc["networks"]:
            chain_seed = bytes.fromhex(network["chain_seed_hex"])
            for case in network["cases"]:
                self.assertEqual(epoch(int(case["height"])), int(case["epoch"]))
                self.assertEqual(epoch_seed(chain_seed, int(case["epoch"])).hex(), case["epoch_seed_hex"])
                checked += 1
        self.assertGreater(checked, 0)

    def test_target_comparison_is_little_endian(self) -> None:
        checked = 0
        distinguishing = 0
        for network in self.doc["networks"]:
            for case in network["cases"]:
                out = bytes.fromhex(case["kryptohash_hex"])
                self.assertEqual(max_difficulty(out), int(case["max_difficulty"]))
                for v in case["verify"]:
                    d = int(v["difficulty"])
                    self.assertEqual(meets_difficulty(out, d), v["valid"], msg=case["note"])
                    checked += 1
                    # Count the entries a big-endian reading would get wrong.
                    if (int.from_bytes(out, "big") * d < 2**256) != v["valid"]:
                        distinguishing += 1
        self.assertGreater(checked, 0)
        self.assertGreater(distinguishing, 0)
