"""Supply-chain audit of 2026-12-04 (docs/audit/2026-12-04-supply-chain.md), finding QBQ-S-17.

website/release.py is a second, independent parser of the signed release manifest. The
manifest format promises that one byte string has one meaning; that holds only if every
parser accepts exactly the same byte strings. This file compares release.py with the
updater (crates/qubiqoin-update), whose behaviour for the same inputs is pinned by
crates/qubiqoin-update/tests/audit_manifest.rs.

    python -m unittest discover -s website/tests -p "audit_*.py"                     the finding is skipped
    QBQ_AUDIT_DEFECTS=1 python -m unittest discover -s website/tests -p "audit_*.py"  the finding fails today
"""
import os
import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

import release as R   # noqa: E402

DEFECTS = os.environ.get("QBQ_AUDIT_DEFECTS") == "1"


def manifest(notes_url):
    return R.encode({
        "network": "mainnet", "version": "1.2.3", "min_supported": "1.0.0", "sequence": 42, "created": 1_800_000_000,
        "mandatory": False, "notes_url": notes_url,
        "assets": [{"platform": 1, "name": "QUBIQOIN-1.2.3-windows-x64-setup.exe", "length": 1234, "sha256": "11" * 32, "sha3_256": "22" * 32}],
    })


def accepted(notes_url):
    try:
        R.parse(manifest(notes_url))
        return True
    except R.ManifestError:
        return False


# What qubiqoin_update::Manifest does with the same notes URL (audit_manifest.rs).
UPDATER_ACCEPTS = [
    "https://qubiqoin.org:8443/releases/1.2.3",
    "https://qubiqoin.org/releases?tag=v1.2.3",
    "https://qubiqoin.org/releases/1.2.3?from=a//b",
]
UPDATER_REFUSES = [
    "https://qubiqoin..org/releases/1.2.3",
    "https://-qubiqoin.org/releases/1.2.3",
    "https://qubiqoin.org/releases/a%00b",
    "https://qubiqoin.org/releases/a%zzb",
]


class Parity(unittest.TestCase):
    def test_audit_holds_the_plain_cases_agree(self):
        self.assertTrue(accepted("https://github.com/qubiqoin/qubiqoin/releases/tag/v1.2.3"))
        for url in ("http://qubiqoin.org/x", "https://qubiqoin.org/a/../b", "https://user@qubiqoin.org/x", "https://qubiqoin.org/a#b", "https://qubiqoin.org/a%2e%2e/b"):
            self.assertFalse(accepted(url), url)

    @unittest.skipUnless(DEFECTS, "QBQ-S-17: release.py and the updater disagree about which signed manifests are valid")
    def test_audit_the_website_and_the_updater_accept_the_same_manifests(self):
        wrong = [("refused here, accepted by the updater", u) for u in UPDATER_ACCEPTS if not accepted(u)]
        wrong += [("accepted here, refused by the updater", u) for u in UPDATER_REFUSES if accepted(u)]
        self.assertEqual(wrong, [])


if __name__ == "__main__":
    unittest.main()
