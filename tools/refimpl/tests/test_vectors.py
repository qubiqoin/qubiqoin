"""The vector generator: determinism, file format, and replay of the generated vectors."""

from __future__ import annotations

import hashlib
import json
import re
from typing import Any, Dict, Iterator

import gen_vectors
from qbqref.address import decode_address
from qbqref.block import check_block_commitments, decode_block
from qbqref.errors import DecodeError
from qbqref.header import decode_header
from qbqref.keys import decode_key_bundle, key_id
from qbqref.policy import decode_policy
from qbqref.tx import decode_tx

from .util import RefTestCase, hand_h, hand_hp

EXPECTED_FILES = [
    "ref-hashes.json",
    "ref-keybundle.json",
    "ref-policy.json",
    "ref-tx.json",
    "ref-sighash.json",
    "ref-address.json",
    "ref-header.json",
    "ref-block.json",
    "ref-merkle.json",
    "ref-names.json",
    "ref-rewards.json",
    "ref-difficulty.json",
    "ref-mmr.json",
    "ref-filter.json",
    "ref-genesis.json",
    "ref-chain.json",
]

_HEX_RE = re.compile(r"^[0-9a-fA-F]+$")


def walk(node: Any) -> Iterator[Any]:
    """Yield every scalar in a JSON document."""
    if isinstance(node, dict):
        for value in node.values():
            yield from walk(value)
    elif isinstance(node, list):
        for value in node:
            yield from walk(value)
    else:
        yield node


class GeneratedVectors(RefTestCase):
    files: Dict[str, bytes]
    docs: Dict[str, Any]

    @classmethod
    def setUpClass(cls) -> None:
        cls.files = gen_vectors.build_all()
        cls.docs = {name: json.loads(data) for name, data in cls.files.items()}

    def test_expected_files(self) -> None:
        self.assertEqual(sorted(self.files), sorted(EXPECTED_FILES))
        for name in self.files:
            self.assertTrue(name.startswith("ref-") and name.endswith(".json"))

    def test_regeneration_is_byte_identical(self) -> None:
        again = gen_vectors.build_all()
        self.assertEqual(sorted(again), sorted(self.files))
        for name, data in self.files.items():
            self.assertEqual(again[name], data, msg=name)

    def test_files_on_disk_match_the_generator(self) -> None:
        missing = [name for name in self.files if not (gen_vectors.DEFAULT_OUT / name).exists()]
        if missing:
            self.skipTest("vector files not generated yet: run tools/refimpl/gen_vectors.py")
        for name, data in self.files.items():
            # Tolerate a checkout that converted LF to CRLF; the generator never emits CR.
            on_disk = gen_vectors.normalize_newlines((gen_vectors.DEFAULT_OUT / name).read_bytes())
            self.assertEqual(on_disk, data, msg=f"{name} is stale: run tools/refimpl/gen_vectors.py")

    def test_document_format(self) -> None:
        for name, doc in self.docs.items():
            with self.subTest(name):
                self.assertEqual(list(doc), ["spec", "generator", "description", "vectors"])
                self.assertEqual(doc["spec"], "consensus-v1")
                self.assertEqual(doc["generator"], "tools/refimpl")
                self.assertIsInstance(doc["description"], str)
                self.assertIsInstance(doc["vectors"], list)
                self.assertGreater(len(doc["vectors"]), 0)

    def test_file_bytes(self) -> None:
        for name, data in self.files.items():
            with self.subTest(name):
                data.decode("ascii")
                self.assertNotIn(b"\r", data)
                self.assertTrue(data.endswith(b"}\n"))

    def test_no_integer_above_2_53_and_no_floats(self) -> None:
        for name, doc in self.docs.items():
            for value in walk(doc):
                self.assertNotIsInstance(value, float, msg=name)
                if isinstance(value, int) and not isinstance(value, bool):
                    self.assertLess(value, 2**53, msg=name)
                    self.assertGreaterEqual(value, 0, msg=name)

    def test_hex_is_lower_case(self) -> None:
        # Byte strings are at least 16 bytes almost everywhere; short all-hex-digit
        # strings such as the name text "ABC" are not byte strings.
        checked = 0
        for name, doc in self.docs.items():
            for value in walk(doc["vectors"]):
                if isinstance(value, str) and len(value) >= 16 and len(value) % 2 == 0 and _HEX_RE.match(value):
                    self.assertEqual(value, value.lower(), msg=name)
                    checked += 1
        self.assertGreater(checked, 1000)

    # -- replay ------------------------------------------------------------

    def test_replay_hashes(self) -> None:
        for v in self.docs["ref-hashes.json"]["vectors"]:
            if v["function"] in ("H", "HP"):
                digest = hashlib.sha3_256(bytes.fromhex(v["sha3_256_input"])).hexdigest()
            else:
                digest = hashlib.sha256(bytes.fromhex(v["data"])).hexdigest()
            self.assertEqual(digest, v["digest"])

    def test_replay_keybundles(self) -> None:
        for v in self.docs["ref-keybundle.json"]["vectors"]:
            enc = bytes.fromhex(v["encoding"])
            if v["valid"]:
                self.assertEqual(decode_key_bundle(enc).encode(), enc)
                self.assertEqual(key_id(enc).hex(), v["key_id"])
            else:
                self.assertRejects(v["reason"], decode_key_bundle, enc, exc=DecodeError)

    def test_replay_policies(self) -> None:
        seen_templates = set()
        for v in self.docs["ref-policy.json"]["vectors"]:
            enc = bytes.fromhex(v["encoding"])
            if v["valid"]:
                policy = decode_policy(enc)
                self.assertEqual(policy.commitment().hex(), v["commitment"])
                self.assertEqual(len(policy.branches), len(v["branches"]))
                seen_templates.add(v["template"])
            else:
                self.assertRejects(v["reason"], decode_policy, enc, exc=DecodeError)
        for template in ("Single owner", "Multisig", "Timelocked savings", "Inheritance", "Escrow", "HTLC"):
            self.assertIn(template, seen_templates)

    def test_replay_transactions(self) -> None:
        kinds = set()
        n_inputs = set()
        flags = set()
        for v in self.docs["ref-tx.json"]["vectors"]:
            enc = bytes.fromhex(v["encoding"])
            self.assertEqual(len(enc), v["size"])
            if v["valid"]:
                tx = decode_tx(enc)
                self.assertEqual(tx.txid().hex(), v["txid"])
                self.assertEqual(tx.wtxid().hex(), v["wtxid"])
                self.assertEqual(tx.encode_base().hex(), v["base"])
                kinds.update(o.kind for o in tx.outputs)
                n_inputs.add(len(tx.inputs))
                flags.update(a.sighash_flag for w in tx.witnesses for a in w.auths)
            else:
                self.assertRejects(v["reason"], decode_tx, enc, exc=DecodeError)
        self.assertEqual(kinds, {0, 1, 2, 3})
        self.assertEqual(n_inputs, {1, 2, 3})
        self.assertEqual(flags, {0x01, 0x02, 0x03, 0x81, 0x82, 0x83})

    def test_replay_addresses(self) -> None:
        hrps = set()
        for v in self.docs["ref-address.json"]["vectors"]:
            if v["valid"]:
                self.assertEqual(decode_address(v["address"], v["hrp"]).hex(), v["commitment"])
                hrps.add(v["hrp"])
            else:
                self.assertRejects(v["reason"], decode_address, v["address"], v["expected_hrp"], exc=DecodeError)
        self.assertEqual(hrps, {"qbq", "tqbq", "dqbq"})

    def test_replay_headers(self) -> None:
        for v in self.docs["ref-header.json"]["vectors"]:
            enc = bytes.fromhex(v["encoding"])
            if v["valid"]:
                self.assertEqual(len(enc), 300)
                h = decode_header(enc)
                self.assertEqual(h.pow_hash().hex(), v["pow_hash"])
                self.assertEqual(h.block_hash().hex(), v["block_hash"])
            else:
                self.assertRejects(v["reason"], decode_header, enc, exc=DecodeError)

    def test_replay_blocks(self) -> None:
        for v in self.docs["ref-block.json"]["vectors"]:
            enc = bytes.fromhex(v["encoding"])
            self.assertEqual(len(enc), v["size"])
            if v["valid"]:
                block = decode_block(enc)
                check_block_commitments(block)
                self.assertEqual(block.header.block_hash().hex(), v["block_hash"])
                self.assertEqual([t.txid().hex() for t in block.txs], v["txids"])
                self.assertEqual([s.block_hash().hex() for s in block.shares], v["share_block_hashes"])
            else:
                self.assertRejects(v["reason"], decode_block, enc, exc=DecodeError)

    def test_genesis_vectors(self) -> None:
        vectors = {v["name"]: v for v in self.docs["ref-genesis.json"]["vectors"]}
        self.assertEqual(len(vectors), 3)
        for name, v in vectors.items():
            self.assertEqual(len(v["parts"]), 38)
            self.assertEqual(len(v["part_labels"]), 38)
            # Recompute genesis_prev, the block hash and DOMAIN from the listed bytes with hashlib only.
            tag = b"Qubiqoin/genesis/v1"
            buf = len(tag).to_bytes(2, "little") + tag
            for part in v["parts"]:
                raw = bytes.fromhex(part)
                buf += len(raw).to_bytes(8, "little") + raw
            self.assertEqual(hashlib.sha3_256(buf).hexdigest(), v["genesis_prev"])
            header = bytes.fromhex(v["genesis_header"])
            self.assertEqual(len(header), 300)
            self.assertEqual(header[12:44].hex(), v["genesis_prev"])
            self.assertEqual(int.from_bytes(header[268:276], "little"), int(v["genesis_time"]))
            self.assertEqual(int.from_bytes(header[276:292], "little"), int(v["initial_difficulty"]))
            self.assertEqual(hand_h("Qubiqoin/block", header).hex(), v["genesis_block_hash"])
            self.assertEqual(
                hand_hp("Qubiqoin/domain/v1", v["chain_id"].encode("ascii"), bytes.fromhex(v["genesis_block_hash"])).hex(),
                v["domain"],
            )
            self.assertEqual(v["placeholder"], name.startswith("mainnet"))
        self.assertEqual((vectors["devnet"]["initial_difficulty"], vectors["devnet"]["genesis_time"]), ("200", "1796342400"))
        self.assertEqual(
            (vectors["testnet"]["initial_difficulty"], vectors["testnet"]["genesis_time"]), ("20000000", "1796342400")
        )
        self.assertEqual(vectors["devnet"]["anchor"], "")
        self.assertEqual(vectors["testnet"]["anchor"], "")

    def test_replay_chain(self) -> None:
        """Replay ref-chain.json with the decoders and hashlib-level recomputation, block by block."""
        vectors = self.docs["ref-chain.json"]["vectors"]
        self.assertEqual([v["type"] for v in vectors], ["genesis"] + ["block"] * 12)
        genesis = vectors[0]
        devnet = {v["name"]: v for v in self.docs["ref-genesis.json"]["vectors"]}["devnet"]
        self.assertEqual(genesis["header"], devnet["genesis_header"])
        self.assertEqual(genesis["block_hash"], devnet["genesis_block_hash"])
        prev = genesis
        pool = 0
        accounts: Dict[str, int] = {}
        utxo_total = 0
        paid_heights = []
        for v in vectors[1:]:
            h = int(v["height"])
            header = decode_header(bytes.fromhex(v["header"]))
            block = decode_block(bytes.fromhex(v["block"]))
            self.assertEqual(block.header, header)
            self.assertEqual((block.shares, block.txs), ((), ()))
            self.assertEqual(header.height, h)
            self.assertEqual(header.nonce, 0)
            self.assertEqual(header.prev.hex(), prev["block_hash"])
            self.assertEqual(header.mmr_root.hex(), prev["next_mmr_root"])
            self.assertEqual(header.timestamp, int(genesis["genesis_time"]) + 60 * h)
            self.assertEqual(header.difficulty, 200)
            self.assertEqual(header.block_hash().hex(), v["block_hash"])
            self.assertEqual(header.payout_digest.hex(), v["payout_digest"])
            self.assertEqual(header.filter_hash.hex(), v["filter_hash"])
            self.assertEqual(hand_h("Qubiqoin/filter/v1", bytes.fromhex(v["filter"])).hex(), v["filter_hash"])
            # Rewards: only the block's own header is credited, with weight = difficulty.
            pool += 500_000_000
            self.assertEqual(str(pool), v["pool_before_credits"])
            credit = pool // 256
            pool -= credit
            miner = v["miner"]
            accounts[miner] = accounts.get(miner, 0) + credit
            self.assertEqual(v["credited"], str(credit))
            for p in v["payouts"]:
                self.assertEqual(int(p["value"]), accounts.pop(p["owner"]))
                utxo_total += int(p["value"])
                self.assertEqual(
                    p["outpoint_txid"],
                    hand_hp("Qubiqoin/payout/v1", bytes.fromhex(prev["block_hash"]), h.to_bytes(8, "little")).hex(),
                )
            if v["payouts"]:
                paid_heights.append(h)
            self.assertEqual(v["pool_after"], str(pool))
            self.assertEqual({a["owner"]: int(a["amount"]) for a in v["accounts_after"]}, accounts)
            self.assertEqual(int(v["utxo_total"]), utxo_total)
            self.assertEqual(int(v["issued"]), 500_000_000 * h)
            self.assertEqual(pool + sum(accounts.values()) + utxo_total, int(v["issued"]))
            self.assertEqual(v["filter"] == "00000000", not v["payouts"])
            prev = v
        self.assertEqual(paid_heights, [5, 6, 11, 12])

    def test_sighash_vector_shape(self) -> None:
        vectors = self.docs["ref-sighash.json"]["vectors"]
        first = vectors[0]
        self.assertEqual(len(first["inputs"]), 3)
        self.assertEqual(len(first["outputs"]), 3)
        self.assertEqual(len(first["cases"]), 18)
        self.assertTrue(all(c["valid"] for c in first["cases"]))
        self.assertEqual(len({c["A"] for c in first["cases"]}), 18)
        second = vectors[1]
        invalid = [(c["input_index"], c["sighash_flag"]) for c in second["cases"] if not c["valid"]]
        self.assertEqual(invalid, [(2, 0x03), (2, 0x83)])

    def test_scenario_covers_accepts_and_rejects(self) -> None:
        scenario = [v for v in self.docs["ref-names.json"]["vectors"] if v["type"] == "scenario"]
        self.assertEqual(len(scenario), 1)
        steps = scenario[0]["steps"]
        self.assertGreater(sum(s["expect"] == "accept" for s in steps), 10)
        reasons = {s["reason"] for s in steps if s["expect"] == "reject"}
        for needed in (
            "register-before-open-height",
            "register-no-matching-commit",
            "register-commit-too-young",
            "register-commit-too-old",
            "register-name-live",
            "update-record-not-active",
            "renew-exceeds-cap",
            "renew-record-not-live",
            "name-record-spent-without-name-output",
            "name-multiple-outputs",
            "name-op-without-record",
            "fee-below-name-fee",
        ):
            self.assertIn(needed, reasons)
