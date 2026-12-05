"""Tests of website/release.py against docs/spec/releases-and-upgrades.md.

    python -m unittest discover -s website/tests -p "test_*.py"
"""
import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

import release as R   # noqa: E402

# The example of section 3 of the specification, byte for byte (191 bytes).
SPEC_EXAMPLE = (
    bytes.fromhex("51 42 51 4d 41 4e 49 46".replace(" ", ""))            # magic "QBQMANIF"
    + bytes.fromhex("0300")                                               # format_version 3
    + bytes.fromhex("08") + b"qubiqoin"                                   # project_id
    + bytes.fromhex("02")                                                 # network testnet
    + bytes.fromhex("01")                                                 # product wallet
    + bytes.fromhex("01")                                                 # channel stable
    + bytes.fromhex("05") + b"1.2.3"                                      # version
    + bytes.fromhex("05") + b"1.0.0"                                      # min_supported
    + bytes.fromhex("0700000000000000")                                   # sequence 7
    + bytes.fromhex("00d2496b00000000")                                   # created 1800000000
    + bytes.fromhex("008d2700")                                           # lifetime 2592000
    + bytes.fromhex("01")                                                 # mandatory
    + bytes.fromhex("2300") + b"https://qubiqoin.org/releases/1.2.3"      # notes_url, 35 bytes
    + bytes.fromhex("01")                                                 # asset_count 1
    + bytes.fromhex("03")                                                 # platform linux-x64-deb
    + bytes.fromhex("18") + b"qubiqoin_1.2.3_amd64.deb"                   # name, 24 bytes
    + bytes.fromhex("9304000000000000")                                   # length 1171
    + bytes.fromhex("ab" * 32)                                            # sha256
    + bytes.fromhex("54" * 32)                                            # sha3_256
)


# The format-4 example of section 3: the same release with format 4 and a
# rollout of 1 % at once, 25 % after one hour and everybody after two (219
# bytes); and halted (192 bytes). manifest::tests::format_4_is_format_3_with_the_documented_rollout_bytes
SPEC_EXAMPLE_4 = (
    SPEC_EXAMPLE[:8] + bytes.fromhex("0400") + SPEC_EXAMPLE[10:]
    + bytes.fromhex("01")                                                 # rollout_state staged
    + bytes.fromhex("00d2496b00000000")                                   # rollout_start 1800000000
    + bytes.fromhex("03")                                                 # step_count 3
    + bytes.fromhex("00000000" "6400")                                    # 0 s, 100
    + bytes.fromhex("100e0000" "c409")                                    # 3600 s, 2500
    + bytes.fromhex("201c0000" "1027")                                    # 7200 s, 10000
)
SPEC_EXAMPLE_4_HALTED = SPEC_EXAMPLE[:8] + bytes.fromhex("0400") + SPEC_EXAMPLE[10:] + bytes.fromhex("02")


def variant(**changes):
    m = R.parse(SPEC_EXAMPLE)
    m.update(changes)
    return m


class Manifest(unittest.TestCase):
    def test_the_documented_example_parses_to_the_documented_values(self):
        self.assertEqual(len(SPEC_EXAMPLE), 191)
        m = R.parse(SPEC_EXAMPLE)
        self.assertEqual(m["network"], "testnet")
        self.assertEqual((m["product"], m["channel"], m["lifetime"]), ("wallet", "stable", 2592000))
        self.assertEqual(m["expires"], 1800000000 + 2592000)
        self.assertEqual(m["version"], "1.2.3")
        self.assertEqual(m["min_supported"], "1.0.0")
        self.assertEqual(m["sequence"], 7)
        self.assertEqual(m["created"], 1800000000)
        self.assertEqual(m["date"], "2027-01-15")
        self.assertTrue(m["mandatory"])
        self.assertEqual(m["notes_url"], "https://qubiqoin.org/releases/1.2.3")
        self.assertEqual(m["assets"], [{"platform": 3, "name": "qubiqoin_1.2.3_amd64.deb", "length": 1171, "sha256": "ab" * 32, "sha3_256": "54" * 32}])

    def test_encoding_is_canonical(self):
        self.assertEqual(R.encode(R.parse(SPEC_EXAMPLE)), SPEC_EXAMPLE)
        self.assertEqual(R.encode(R.parse(SPEC_EXAMPLE_4)), SPEC_EXAMPLE_4)
        self.assertEqual(R.encode(R.parse(SPEC_EXAMPLE_4_HALTED)), SPEC_EXAMPLE_4_HALTED)

    def test_format_4_carries_the_rollout(self):
        self.assertEqual((len(SPEC_EXAMPLE_4), len(SPEC_EXAMPLE_4_HALTED)), (219, 192))
        m = R.parse(SPEC_EXAMPLE_4)
        self.assertEqual(m["format"], 4)
        self.assertEqual(m["rollout"], {"state": "staged", "start": 1800000000, "steps": [(0, 100), (3600, 2500), (7200, 10000)]})
        self.assertEqual(R.parse(SPEC_EXAMPLE_4_HALTED)["rollout"], {"state": "halted"})
        old = R.parse(SPEC_EXAMPLE)
        self.assertEqual((old["format"], old["rollout"]), (3, None))
        # Everything but the rollout reads as in format 3.
        for key in ("version", "sequence", "assets", "expires"):
            self.assertEqual(m[key], old[key])
        staged = R.parse(SPEC_EXAMPLE_4)
        bad = {
            "unknown state": SPEC_EXAMPLE_4_HALTED[:-1] + b"\x03",
            "no steps": SPEC_EXAMPLE[:8] + b"\x04\x00" + SPEC_EXAMPLE[10:] + b"\x01" + bytes(8) + b"\x00",
            "byte after the rollout": SPEC_EXAMPLE_4 + b"\x00",
            "cut rollout": SPEC_EXAMPLE_4[:-1],
            "format 4 without a rollout": SPEC_EXAMPLE[:8] + b"\x04\x00" + SPEC_EXAMPLE[10:],
            "format 5": SPEC_EXAMPLE[:8] + b"\x05\x00" + SPEC_EXAMPLE[10:],
        }
        for name, steps, start in [
            ("share 0", [(0, 0)], 1800000000),
            ("share over 10000", [(0, 10001)], 1800000000),
            ("offsets not ascending", [(0, 10), (0, 20)], 1800000000),
            ("shares not ascending", [(0, 20), (60, 20)], 1800000000),
            ("offset over 90 days", [(7_776_001, 20)], 1800000000),
            ("nine steps", [(i, i + 1) for i in range(9)], 1800000000),
            ("start after expiry", [(0, 100)], 1800000000 + 2592000 + 1),
        ]:
            bad[name] = R.encode(dict(staged, rollout={"state": "staged", "start": start, "steps": steps}))
        for name, data in bad.items():
            with self.assertRaises(R.ManifestError, msg=name):
                R.parse(data)

    def test_anything_else_is_refused(self):
        bad = {
            "truncated": SPEC_EXAMPLE[:-1],
            "trailing byte": SPEC_EXAMPLE + b"\x00",
            "wrong magic": b"QBQROTAT" + SPEC_EXAMPLE[8:],
            "format version 2": SPEC_EXAMPLE[:8] + b"\x02\x00" + SPEC_EXAMPLE[10:],
            "format version 1": SPEC_EXAMPLE[:8] + b"\x01\x00" + SPEC_EXAMPLE[10:],
            "unknown product": SPEC_EXAMPLE[:20] + b"\x02" + SPEC_EXAMPLE[21:],
            "beta channel for a final version": SPEC_EXAMPLE[:21] + b"\x02" + SPEC_EXAMPLE[22:],
            "another project": SPEC_EXAMPLE.replace(b"\x08qubiqoin", b"\x08qubiqoim", 1),
            "unknown network": SPEC_EXAMPLE[:19] + b"\x04" + SPEC_EXAMPLE[20:],
            "empty": b"",
            "too long": SPEC_EXAMPLE + b"\x00" * 17000,
        }
        for name, data in bad.items():
            with self.assertRaises(R.ManifestError, msg=name):
                R.parse(data)

    def test_rules_of_section_3(self):
        asset = R.parse(SPEC_EXAMPLE)["assets"][0]
        cases = {
            "version with a leading zero": variant(version="01.2.3"),
            "min_supported newer than version": variant(min_supported="1.2.4"),
            "sequence 0": variant(sequence=0),
            "lifetime under an hour": variant(lifetime=3599),
            "lifetime over 90 days": variant(lifetime=7_776_001),
            "stable channel for a pre-release": variant(version="1.2.3-rc.1", min_supported="1.0.0", channel="stable",
                                                        assets=[dict(asset, name="qubiqoin_1.2.3-rc.1_amd64.deb")]),
            "version only as a substring": variant(assets=[dict(asset, name="qubiqoin_11.2.3_amd64.deb")]),
            "http notes url": variant(notes_url="http://qubiqoin.org/releases/1.2.3"),
            "notes url with a dot segment": variant(notes_url="https://qubiqoin.org/../x"),
            "no assets": variant(assets=[]),
            "unknown platform": variant(assets=[dict(asset, platform=6)]),
            "platforms not ascending": variant(assets=[dict(asset, platform=4, name="qubiqoin-1.2.3-linux-x64.tar.gz"), asset]),
            "two files for one platform": variant(assets=[asset, dict(asset, name="other_1.2.3.deb")]),
            "name without the version": variant(assets=[dict(asset, name="qubiqoin_amd64.deb")]),
            "name with a path": variant(assets=[dict(asset, name="../qubiqoin_1.2.3_amd64.deb")]),
            "device name": variant(assets=[dict(asset, name="CON.1.2.3")]),
            "length 0": variant(assets=[dict(asset, length=0)]),
            "length over 512 MiB": variant(assets=[dict(asset, length=536_870_913)]),
        }
        for name, m in cases.items():
            with self.assertRaises(R.ManifestError, msg=name):
                R.parse(R.encode(m))
        same = variant(assets=[asset, dict(asset, platform=4, name="QUBIQOIN_1.2.3_AMD64.DEB")])
        with self.assertRaises(R.ManifestError, msg="names equal ignoring case"):
            R.parse(R.encode(same))

    def test_versions(self):
        for good in ["0.0.1", "1.10.0", "1.2.0-rc.1", "1.2.3-alpha.beta", "1.0.0-0.3.7", "1.0.0-x-y-z"]:
            self.assertTrue(R.version_ok(good), good)
        for bad in ["1.2", "v1.2.3", "01.2.3", "1.2.3+build", "1.2.3-", "1.2.3-a..b", "1.2.3-01", "1.2.3 ", "1.2.3-\u00e9", "1234567890.0.0", ""]:
            self.assertFalse(R.version_ok(bad), bad)
        order = ["1.2.0-alpha", "1.2.0-alpha.1", "1.2.0-alpha.beta", "1.2.0-beta", "1.2.0-beta.2", "1.2.0-beta.11", "1.2.0-rc.1", "1.2.0", "1.9.0", "1.10.0"]
        self.assertEqual(sorted(order, key=R.version_key), order)

    def test_download_addresses_come_from_signed_fields_only(self):
        self.assertEqual(R.asset_url("1.2.3", "qubiqoin_1.2.3_amd64.deb"),
                         "https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.3/qubiqoin_1.2.3_amd64.deb")
        self.assertEqual(R.notes_url("1.2.3"), "https://github.com/qubiqoin/qubiqoin/releases/tag/v1.2.3")
        self.assertEqual(R.manifest_urls("1.2.3", "mainnet"),
                         ("https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.3/qubiqoin-mainnet.manifest",
                          "https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.3/qubiqoin-mainnet.manifest.sig"))


if __name__ == "__main__":
    unittest.main()
