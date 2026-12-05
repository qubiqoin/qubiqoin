#!/usr/bin/env python3
"""Deterministic test-vector generator for the QUBIQOIN consensus specification v1.

Writes ``ref-*.json`` files to ``docs/spec/vectors/`` using the independent
reference implementation in ``tools/refimpl/qbqref``.

    python tools/refimpl/gen_vectors.py            # write the files
    python tools/refimpl/gen_vectors.py --check    # compare with the files on disk
    python tools/refimpl/gen_vectors.py --out DIR  # write somewhere else

Determinism: no clock, no ``os.urandom``, no ``random`` module. All synthetic
material comes from ``qbqref.synthetic`` (SHAKE256 of fixed labels). Running
the generator twice produces byte-identical files.

File format: ``{"spec": "consensus-v1", "generator": "tools/refimpl",
"description": ..., "vectors": [...]}``. Byte strings are lower-case hex. u64
and u128 quantities (values, heights, timestamps, difficulties) are decimal
strings because they may exceed 2**53; u8, u16 and u32 quantities and plain
counts are JSON numbers.

IMPORTANT: key bundles and signatures in these files are synthetic opaque
bytes. They are not valid ML-DSA / SLH-DSA keys or signatures.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple

sys.path.insert(0, str(Path(__file__).resolve().parent))

from qbqref import SPEC_NAME  # noqa: E402
from qbqref.address import bech32m_encode, convertbits, decode_address, encode_address  # noqa: E402
from qbqref.block import Block, check_block_commitments, decode_block  # noqa: E402
from qbqref.codec import u32, u64, u128  # noqa: E402
from qbqref.difficulty import difficulty_floor, next_difficulty  # noqa: E402
from qbqref.errors import SpecError, ValidationError  # noqa: E402
from qbqref.filter import (  # noqa: E402
    FILTER_M,
    FILTER_P,
    block_filter_elements,
    build_filter,
    decode_filter,
    filter_key,
    filter_match,
    filter_values,
    name_element,
)
from qbqref.chain import ChainState, build_block, connect_block, genesis_state  # noqa: E402
from qbqref.genesis import (  # noqa: E402
    anchor_bytes,
    genesis_header,
    genesis_message,
    genesis_prev,
    labelled_genesis_parts,
)
from qbqref.hashes import H, HP, sha256  # noqa: E402
from qbqref.header import Header, block_hash as header_block_hash, decode_header, median_time_past  # noqa: E402
from qbqref.keys import KEY_BUNDLE_LEN, decode_key_bundle, key_id  # noqa: E402
from qbqref.merkle import filter_hash, payout_digest, share_root, tx_root, witness_root  # noqa: E402
from qbqref.mmr import Mmr, leaf as mmr_leaf, verify as mmr_verify  # noqa: E402
from qbqref.names import commit_hash, name_fee_for_length, name_syntax_error  # noqa: E402
from qbqref.params import COIN, DEVNET, MAINNET, MAX_SUPPLY, TESTNET, NetworkParams  # noqa: E402
from qbqref.policy import Branch, Policy, decode_policy, make_policy  # noqa: E402
from qbqref.rewards import (  # noqa: E402
    Account,
    RewardState,
    apply_rewards,
    commit_effects,
    issued_through,
    mul_div,
    payout_txid,
    subsidy,
)
from qbqref.sighash import FLAG_NAMES, auth_message, domain, sighash_message, sighash_preimage  # noqa: E402
from qbqref.synthetic import (  # noqa: E402
    DetRng,
    base_only_tx,
    single_owner_policy,
    synth,
    synth_auth,
    synth_bundle,
    synth_hash,
    synth_key_id,
)
from qbqref.tx import (  # noqa: E402
    VALID_SIGHASH_FLAGS,
    Auth,
    DataOut,
    NameCommitOut,
    NameOut,
    Outpoint,
    PayOut,
    Tx,
    TxIn,
    TxOut,
    Witness,
    decode_tx,
)
from qbqref.validate import BlockContext, UtxoEntry, validate_tx  # noqa: E402

GENERATOR = "tools/refimpl"
DEFAULT_OUT = Path(__file__).resolve().parents[2] / "docs" / "spec" / "vectors"

CONVENTIONS = (
    " Conventions: byte strings are lower-case hex; u64 and u128 quantities are decimal strings;"
    " u8, u16, u32 and counts are JSON numbers."
)
SYNTHETIC_NOTE = (
    " Synthetic bytes are synth(label, n) = SHAKE256('qbqref/synthetic/v1/' || label)[:n];"
    " a synthetic key bundle is 0x01 || synth(label + '/ml_pk', 2592) || synth(label + '/slh_pk', 64)."
    " Synthetic keys and signatures are opaque test bytes, not valid ML-DSA / SLH-DSA material."
)

# Placeholder genesis hash used wherever DOMAIN is needed (stated in the files that use it).
PLACEHOLDER_GENESIS_HASH = bytes(range(32))


def hx(data: bytes) -> str:
    """Lower-case hex."""
    return bytes(data).hex()


def ds(value: int) -> str:
    """Decimal string for integers that may exceed 2**53."""
    return str(value)


def document(description: str, vectors: List[Dict[str, Any]]) -> Dict[str, Any]:
    return {"spec": SPEC_NAME, "generator": GENERATOR, "description": description, "vectors": vectors}


def reject_code(fn: Callable[..., Any], *args: Any) -> str:
    """Run ``fn`` and return the rejection code; fail loudly if it is accepted."""
    try:
        fn(*args)
    except SpecError as exc:
        return exc.code
    raise AssertionError("expected a rejection")


# ---------------------------------------------------------------------------
# ref-hashes.json
# ---------------------------------------------------------------------------


def gen_hashes() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []

    def h_case(tag: str, data: bytes, note: str) -> None:
        t = tag.encode("ascii")
        preimage = len(t).to_bytes(2, "little") + t + data
        vectors.append(
            {
                "function": "H",
                "note": note,
                "tag": tag,
                "data": hx(data),
                "sha3_256_input": hx(preimage),
                "digest": hx(H(tag, data)),
            }
        )

    def hp_case(tag: str, parts: Sequence[bytes], note: str) -> None:
        t = tag.encode("ascii")
        preimage = len(t).to_bytes(2, "little") + t
        for p in parts:
            preimage += len(p).to_bytes(8, "little") + p
        vectors.append(
            {
                "function": "HP",
                "note": note,
                "tag": tag,
                "parts": [hx(p) for p in parts],
                "sha3_256_input": hx(preimage),
                "digest": hx(HP(tag, *parts)),
            }
        )

    h_case("", b"", "empty tag, empty data")
    h_case("Qubiqoin/policy/v1", b"", "empty data")
    h_case("Qubiqoin/txid/v1", b"abc", "short data")
    h_case("Qubiqoin/wtxid/v1", b"abc", "same data, different tag")
    h_case("Qubiqoin/keybundle/v1", bytes(range(256)), "256 bytes 00..ff")
    h_case("Qubiqoin/block", bytes(300), "300 zero bytes")
    h_case("Qubiqoin/header/pow", bytes(292), "292 zero bytes")
    h_case("Qubiqoin/txroot/empty", b"", "empty tx_root (section 8.5)")
    h_case("Qubiqoin/witnessroot/empty", b"", "empty witness_root (section 8.5)")
    h_case("Qubiqoin/shares", u32(0), "share_root of no shares")
    h_case("Qubiqoin/payouts", u32(0), "payout_digest of no payouts")
    h_case("Qubiqoin/filter/v1", u32(0), "filter_hash of the empty filter")
    h_case("Qubiqoin/sighash/v1", synth("hashes/1000", 1000), "1000 synthetic bytes, label hashes/1000")

    hp_case("Qubiqoin/domain/v1", [], "no parts")
    hp_case("Qubiqoin/domain/v1", [b""], "one empty part")
    hp_case("Qubiqoin/domain/v1", [b"", b""], "two empty parts")
    hp_case("Qubiqoin/auth/v1", [b"abc"], "one part")
    hp_case("Qubiqoin/auth/v1", [b"ab", b"c"], "part boundary ab|c")
    hp_case("Qubiqoin/auth/v1", [b"a", b"bc"], "part boundary a|bc")
    hp_case("Qubiqoin/domain/v1", [DEVNET.chain_id.encode("ascii"), PLACEHOLDER_GENESIS_HASH], "DOMAIN for devnet with the placeholder genesis hash 00..1f")
    hp_case("Qubiqoin/payout/v1", [bytes(32), u64(1)], "payout txid, zero parent hash, height 1")
    hp_case("Qubiqoin/mmr/root", [bytes(32), u128(0), u64(0)], "root of the empty MMR")
    hp_case("KryptoHash/v1/epoch-seed", [synth_hash("hashes/chain-seed"), u64(3)], "epoch seed layout (section 8.3), synthetic chain seed")
    hp_case(
        "Qubiqoin/qid/commit/v1",
        [b"alice", bytes(32), b"\xff" * 32, b"\x11" * 32, b"\x22" * 32],
        "name commit hash layout: name, salt, owner, target, committer (section 9.3)",
    )
    hp_case("Qubiqoin/filter/key/v1", [synth("hashes/long-part", 5000), b"\x00"], "5000-byte part")

    for data, note in ((b"", "empty"), (b"abc", "abc"), (bytes(32), "32 zero bytes (a hash-lock preimage)"), (synth_hash("hashes/preimage"), "synthetic preimage")):
        vectors.append({"function": "SHA-256", "note": note, "data": hx(data), "digest": hx(sha256(data))})

    return document(
        "Section 1.1: H(tag, data) = SHA3-256(u16(len(tag)) || tag || data) and "
        "HP(tag, p1..pn) = SHA3-256(u16(len(tag)) || tag || (u64(len(pi)) || pi)*). "
        "sha3_256_input is the exact byte string fed to SHA3-256. SHA-256 entries cover hash locks (section 4)."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-keybundle.json
# ---------------------------------------------------------------------------

BUNDLE_LABELS = ("alice", "bob", "carol", "dave", "erin", "frank")


def gen_keybundle() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    for label in BUNDLE_LABELS:
        enc = synth_bundle(label)
        decode_key_bundle(enc)
        vectors.append({"valid": True, "label": label, "encoding": hx(enc), "key_id": hx(key_id(enc))})
    for name, enc in (
        ("all-zero keys", b"\x01" + bytes(KEY_BUNDLE_LEN - 1)),
        ("all-ff keys", b"\x01" + b"\xff" * (KEY_BUNDLE_LEN - 1)),
    ):
        vectors.append({"valid": True, "label": name, "encoding": hx(enc), "key_id": hx(key_id(enc))})

    alice = synth_bundle("alice")
    invalid = [
        ("profile 0x00", b"\x00" + alice[1:]),
        ("profile 0x02", b"\x02" + alice[1:]),
        ("profile 0xff", b"\xff" + alice[1:]),
        ("one byte short (2656 bytes)", alice[:-1]),
        ("one byte long (2658 bytes)", alice + b"\x00"),
        ("empty", b""),
    ]
    for name, enc in invalid:
        vectors.append({"valid": False, "label": name, "encoding": hx(enc), "reason": reject_code(decode_key_bundle, enc)})

    return document(
        "Section 3.1: KeyBundle = 0x01 || ml_pk[2592] || slh_pk[64] (2657 bytes), "
        "key_id = H('Qubiqoin/keybundle/v1', KeyBundle). Valid entries give the encoding and key id; "
        "invalid entries give an encoding that a strict decoder must reject and the reason."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-policy.json
# ---------------------------------------------------------------------------


def branch_json(b: Branch) -> Dict[str, Any]:
    return {
        "flags": b.flags,
        "k": b.k,
        "n": b.n,
        "key_ids": [hx(k) for k in b.key_ids],
        "hashlock": hx(b.hashlock) if b.hashlock is not None else None,
        "after_height": ds(b.after_height) if b.after_height is not None else None,
        "after_time": ds(b.after_time) if b.after_time is not None else None,
        "older": b.older,
    }


def policy_templates() -> List[Tuple[str, str, Policy]]:
    """(name, template, policy) for every template of section 4 plus edge cases."""
    kid = synth_key_id
    secret = synth_hash("policy/htlc-secret")
    out: List[Tuple[str, str, Policy]] = [
        ("single-owner-alice", "Single owner", make_policy([Branch(k=1, key_ids=(kid("alice"),))])),
        ("single-owner-bob", "Single owner", make_policy([Branch(k=1, key_ids=(kid("bob"),))])),
        ("multisig-2-of-3", "Multisig", make_policy([Branch(k=2, key_ids=(kid("alice"), kid("bob"), kid("carol")))])),
        ("multisig-1-of-2", "Multisig", make_policy([Branch(k=1, key_ids=(kid("alice"), kid("bob")))])),
        (
            "multisig-16-of-16",
            "Multisig",
            make_policy([Branch(k=16, key_ids=tuple(kid(f"multisig/{i}") for i in range(16)))]),
        ),
        (
            "savings-after-height",
            "Timelocked savings",
            make_policy([Branch(k=1, key_ids=(kid("alice"),), after_height=1_000_000)]),
        ),
        (
            "savings-after-time",
            "Timelocked savings",
            make_policy([Branch(k=2, key_ids=(kid("alice"), kid("bob")), after_time=1_900_000_000)]),
        ),
        (
            "inheritance-older",
            "Inheritance",
            make_policy([Branch(k=1, key_ids=(kid("alice"),)), Branch(k=1, key_ids=(kid("bob"),), older=525_600)]),
        ),
        (
            "inheritance-after-height",
            "Inheritance",
            make_policy([Branch(k=1, key_ids=(kid("alice"),)), Branch(k=1, key_ids=(kid("bob"),), after_height=2_000_000)]),
        ),
        ("escrow-2-of-3", "Escrow", make_policy([Branch(k=2, key_ids=(kid("alice"), kid("bob"), kid("dave")))])),
        (
            "htlc",
            "HTLC",
            make_policy(
                [
                    Branch(k=1, key_ids=(kid("bob"),), hashlock=sha256(secret)),
                    Branch(k=1, key_ids=(kid("alice"),), after_height=500_000),
                ]
            ),
        ),
        (
            "all-conditions-one-branch",
            "(not a named template)",
            make_policy(
                [
                    Branch(
                        k=1,
                        key_ids=(kid("alice"), kid("bob")),
                        hashlock=sha256(secret),
                        after_height=2**64 - 1,
                        after_time=2**64 - 1,
                        older=2**32 - 1,
                    )
                ]
            ),
        ),
        (
            "minimum-time-locks",
            "(not a named template)",
            make_policy([Branch(k=1, key_ids=(kid("alice"),), after_height=1, after_time=1, older=1)]),
        ),
        (
            "same-key-in-two-branches",
            "(not a named template)",
            make_policy([Branch(k=1, key_ids=(kid("alice"),)), Branch(k=1, key_ids=(kid("alice"),), older=10)]),
        ),
    ]
    branches = []
    for b in range(8):
        branches.append(
            Branch(
                k=16,
                key_ids=tuple(kid(f"max/{b}/{i}") for i in range(16)),
                hashlock=synth_hash(f"max/{b}/hashlock"),
                after_height=100 + b,
                after_time=200 + b,
                older=300 + b,
            )
        )
    out.append(("maximum-size-4538-bytes", "(not a named template)", make_policy(branches)))
    return out


def raw_branch(flags: int, k: int, keys: Sequence[bytes], tail: bytes = b"") -> bytes:
    return bytes([flags, k, len(keys)]) + b"".join(keys) + tail


def raw_policy(branches: Sequence[bytes], version: int = 1, count: Optional[int] = None) -> bytes:
    return bytes([version, len(branches) if count is None else count]) + b"".join(branches)


def invalid_policies() -> List[Tuple[str, bytes]]:
    """(description, encoding) pairs; each has exactly one fault."""
    keys = sorted(synth_key_id(f"invalid-policy/{i}") for i in range(17))
    a, b, c = keys[0], keys[1], keys[2]
    good = raw_policy([raw_branch(0, 1, [a])])
    nine = [raw_branch(0, 1, [k]) for k in keys[:9]]
    return [
        ("empty input", b""),
        ("only the version byte", b"\x01"),
        ("truncated: last byte of the only key id missing", good[:-1]),
        ("truncated: n_branches = 2 but only one branch present", raw_policy([raw_branch(0, 1, [a])], count=2)),
        ("trailing byte after a valid policy", good + b"\x00"),
        ("version 0", raw_policy([raw_branch(0, 1, [a])], version=0)),
        ("version 2", raw_policy([raw_branch(0, 1, [a])], version=2)),
        ("n_branches = 0", b"\x01\x00"),
        ("n_branches = 9 (nine valid ascending branches)", raw_policy(nine)),
        ("reserved flag bit 4 set", raw_policy([raw_branch(0x10, 1, [a])])),
        ("reserved flag bit 5 set", raw_policy([raw_branch(0x20, 1, [a])])),
        ("reserved flag bit 6 set", raw_policy([raw_branch(0x40, 1, [a])])),
        ("reserved flag bit 7 set", raw_policy([raw_branch(0x80, 1, [a])])),
        ("k = 0", raw_policy([raw_branch(0, 0, [a])])),
        ("k > n (k = 2, n = 1)", raw_policy([raw_branch(0, 2, [a])])),
        ("k > n (k = 4, n = 3)", raw_policy([raw_branch(0, 4, [a, b, c])])),
        ("n = 0", raw_policy([raw_branch(0, 1, [])])),
        ("n = 17 (seventeen ascending key ids)", raw_policy([raw_branch(0, 1, keys)])),
        ("key ids not ascending (second < first)", raw_policy([raw_branch(0, 1, [b, a])])),
        ("key ids not ascending (third < second)", raw_policy([raw_branch(0, 2, [a, c, b])])),
        ("duplicate key ids", raw_policy([raw_branch(0, 1, [a, a])])),
        ("branches not ascending", raw_policy([raw_branch(0, 1, [b]), raw_branch(0, 1, [a])])),
        (
            "branches not ascending (flags byte decides)",
            raw_policy([raw_branch(0x08, 1, [a], u32(5)), raw_branch(0x00, 1, [b])]),
        ),
        ("duplicate branches", raw_policy([raw_branch(0, 1, [a]), raw_branch(0, 1, [a])])),
        ("after_height = 0", raw_policy([raw_branch(0x02, 1, [a], u64(0))])),
        ("after_time = 0", raw_policy([raw_branch(0x04, 1, [a], u64(0))])),
        ("older = 0", raw_policy([raw_branch(0x08, 1, [a], u32(0))])),
        ("hashlock flag set but only 31 hashlock bytes", raw_policy([raw_branch(0x01, 1, [a], bytes(31))])),
        ("older flag clear but 4 extra bytes present", raw_policy([raw_branch(0x00, 1, [a], u32(5))])),
    ]


def gen_policy() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    for name, template, policy in policy_templates():
        enc = policy.encode()
        assert decode_policy(enc) == policy
        vectors.append(
            {
                "valid": True,
                "name": name,
                "template": template,
                "version": policy.version,
                "branches": [branch_json(b) for b in policy.branches],
                "size": len(enc),
                "encoding": hx(enc),
                "commitment": hx(policy.commitment()),
            }
        )
    for description, enc in invalid_policies():
        vectors.append(
            {"valid": False, "name": description, "reason": reject_code(decode_policy, enc), "encoding": hx(enc)}
        )
    return document(
        "Section 4: policies. Valid entries cover every standard template with the canonical encoding and "
        "commitment = H('Qubiqoin/policy/v1', Policy). Key ids are key ids of synthetic key bundles (label in "
        "the generator source). Invalid entries are encodings a strict decoder must reject; each has exactly "
        "one fault, named by 'name', and 'reason' is the reference implementation's rejection code."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-tx.json
# ---------------------------------------------------------------------------


def txout_json(out: TxOut) -> Dict[str, Any]:
    if isinstance(out, PayOut):
        body: Dict[str, Any] = {"kind": 0, "kind_name": "PAY", "value": ds(out.value), "commitment": hx(out.commitment)}
    elif isinstance(out, DataOut):
        body = {"kind": 1, "kind_name": "DATA", "payload": hx(out.payload)}
    elif isinstance(out, NameCommitOut):
        body = {
            "kind": 2,
            "kind_name": "NAME_COMMIT",
            "value": ds(out.value),
            "commitment": hx(out.commitment),
            "commit_hash": hx(out.commit_hash),
        }
    else:
        body = {
            "kind": 3,
            "kind_name": "NAME",
            "value": ds(out.value),
            "commitment": hx(out.commitment),
            "op": out.op,
            "name": hx(out.name),
            "name_ascii": out.name.decode("ascii", "replace"),
            "target": hx(out.target),
            "salt": hx(out.salt) if out.salt is not None else None,
        }
    body["encoding"] = hx(out.encode())
    return body


def txin_json(txin: TxIn) -> Dict[str, Any]:
    return {"prev_txid": hx(txin.prev_txid), "prev_index": txin.prev_index}


def witness_json(w: Witness) -> Dict[str, Any]:
    return {
        "policy": hx(w.policy),
        "branch": w.branch,
        "preimage": hx(w.preimage) if w.preimage is not None else None,
        "n_auth": len(w.auths),
        "auths": [
            {
                "key_index": a.key_index,
                "sighash_flag": a.sighash_flag,
                "key_id": hx(key_id(a.key_bundle)),
                "key_bundle_sha3_256": hx(hashlib.sha3_256(a.key_bundle).digest()),
                "ml_sig_sha3_256": hx(hashlib.sha3_256(a.ml_sig).digest()),
                "slh_sig_sha3_256": hx(hashlib.sha3_256(a.slh_sig).digest()),
            }
            for a in w.auths
        ],
    }


def opaque_witness(label: str, policy: Policy, branch: int, signers: Sequence[str], flag: int = 0x01, preimage: Optional[bytes] = None) -> Witness:
    """A structurally complete witness whose signatures are opaque synthetic bytes."""
    b = policy.branches[branch]
    indexed = sorted((b.key_ids.index(synth_key_id(s)), s) for s in signers)
    auths = tuple(synth_auth(f"{label}/{s}", idx, flag, s) for idx, s in indexed)
    return Witness(policy=policy.encode(), branch=branch, preimage=preimage, auths=auths)


def valid_transactions() -> List[Tuple[str, str, Tx]]:
    alice = single_owner_policy("alice")
    bob = single_owner_policy("bob")
    carol = single_owner_policy("carol")
    multisig = make_policy([Branch(k=2, key_ids=(synth_key_id("alice"), synth_key_id("bob"), synth_key_id("carol")))])
    secret = synth_hash("tx/htlc-secret")
    htlc = make_policy(
        [
            Branch(k=1, key_ids=(synth_key_id("bob"),), hashlock=sha256(secret)),
            Branch(k=1, key_ids=(synth_key_id("alice"),), after_height=500_000),
        ]
    )
    salt = synth_hash("tx/salt")
    target = synth_hash("tx/target")

    def txin(label: str, index: int = 0) -> TxIn:
        return TxIn(prev_txid=synth_hash("tx/prev/" + label), prev_index=index)

    out: List[Tuple[str, str, Tx]] = []
    out.append(
        (
            "one-input-pay",
            "1 input, 1 PAY output, single-owner witness, flag ALL",
            Tx(
                inputs=(txin("a"),),
                outputs=(PayOut(12_345_678, bob.commitment()),),
                witnesses=(opaque_witness("tx/1", alice, 0, ["alice"]),),
            ),
        )
    )
    out.append(
        (
            "two-inputs-pay-data",
            "2 inputs, PAY + DATA outputs; second witness uses NONE|ANYONECANPAY",
            Tx(
                inputs=(txin("b", 0), txin("b", 1)),
                outputs=(PayOut(5 * COIN, carol.commitment()), DataOut(b"qubiqoin reference vector")),
                witnesses=(
                    opaque_witness("tx/2a", alice, 0, ["alice"]),
                    opaque_witness("tx/2b", bob, 0, ["bob"], flag=0x82),
                ),
            ),
        )
    )
    out.append(
        (
            "three-inputs-all-kinds",
            "3 inputs, outputs of kinds 0, 1, 2 and 3 (REGISTER); flags ALL, SINGLE, SINGLE|ANYONECANPAY",
            Tx(
                inputs=(txin("c", 7), txin("d", 0), txin("e", 2**32 - 1)),
                outputs=(
                    PayOut(1, alice.commitment()),
                    DataOut(b""),
                    NameCommitOut(
                        2 * COIN,
                        bob.commitment(),
                        commit_hash(b"future-name", salt, bob.commitment(), target, bob.commitment()),
                    ),
                    NameOut(3 * COIN, carol.commitment(), 0, b"alice", target, salt),
                ),
                witnesses=(
                    opaque_witness("tx/3a", alice, 0, ["alice"]),
                    opaque_witness("tx/3b", bob, 0, ["bob"], flag=0x03),
                    opaque_witness("tx/3c", carol, 0, ["carol"], flag=0x83),
                ),
            ),
        )
    )
    out.append(
        (
            "name-update",
            "1 input, NAME output with op = 1 (UPDATE), no salt",
            Tx(
                inputs=(txin("f"),),
                outputs=(NameOut(COIN, bob.commitment(), 1, b"q-id", target),),
                witnesses=(opaque_witness("tx/4", alice, 0, ["alice"]),),
            ),
        )
    )
    out.append(
        (
            "name-renew-32-byte-name",
            "2 inputs, NAME output with op = 2 (RENEW) and a 32-byte name, plus change",
            Tx(
                inputs=(txin("g"), txin("h")),
                outputs=(
                    NameOut(COIN, alice.commitment(), 2, b"a23456789-123456789-123456789-12", target),
                    PayOut(MAX_SUPPLY - COIN, alice.commitment()),
                ),
                witnesses=(
                    opaque_witness("tx/5a", alice, 0, ["alice"]),
                    opaque_witness("tx/5b", alice, 0, ["alice"], flag=0x81),
                ),
            ),
        )
    )
    out.append(
        (
            "multisig-2-of-3",
            "1 input spent with a 2-of-3 branch (two Auths, ascending key_index)",
            Tx(
                inputs=(txin("i"),),
                outputs=(PayOut(42, carol.commitment()),),
                witnesses=(opaque_witness("tx/6", multisig, 0, ["alice", "carol"]),),
            ),
        )
    )
    out.append(
        (
            "htlc-claim-with-preimage",
            "1 input, HTLC claim branch: has_preimage = 1",
            Tx(
                inputs=(txin("j"),),
                outputs=(PayOut(1_000, bob.commitment()),),
                witnesses=(opaque_witness("tx/7", htlc, 0, ["bob"], preimage=secret),),
            ),
        )
    )
    out.append(
        (
            "htlc-refund",
            "1 input, HTLC refund branch (branch = 1), zero-value PAY output and 80-byte DATA",
            Tx(
                inputs=(txin("k"),),
                outputs=(PayOut(0, alice.commitment()), DataOut(synth("tx/data80", 80))),
                witnesses=(opaque_witness("tx/8", htlc, 1, ["alice"], flag=0x02),),
            ),
        )
    )
    return out


def invalid_transactions() -> List[Tuple[str, bytes]]:
    """(description, encoding); each is the baseline transaction with exactly one fault."""
    alice = single_owner_policy("alice")
    policy_bytes = alice.encode()
    commitment = synth_hash("tx/invalid/commitment")
    in0 = TxIn(prev_txid=synth_hash("tx/invalid/prev"), prev_index=0)
    in1 = TxIn(prev_txid=synth_hash("tx/invalid/prev"), prev_index=1)
    out0 = PayOut(1000, commitment)
    w0 = opaque_witness("tx/invalid/w0", alice, 0, ["alice"])
    w1 = opaque_witness("tx/invalid/w1", alice, 0, ["alice"])
    auth0 = w0.auths[0]
    base = Tx(inputs=(in0,), outputs=(out0,), witnesses=(w0,))
    enc = base.encode()
    assert decode_tx(enc) == base

    off_kind = 2 + 2 + 36 + 2
    off_witness = off_kind + 41
    off_has_preimage = off_witness + 2 + len(policy_bytes) + 1
    off_flag = off_has_preimage + 3
    off_profile = off_flag + 1

    def patch(offset: int, value: bytes) -> bytes:
        return enc[:offset] + value + enc[offset + len(value) :]

    def one_out(out: TxOut) -> bytes:
        return Tx(inputs=(in0,), outputs=(out,), witnesses=(w0,)).encode_unchecked()

    def with_flag(flag: int) -> Auth:
        return Auth(auth0.key_index, flag, auth0.key_bundle, auth0.ml_sig, auth0.slh_sig)

    name_out = lambda name, op=1: NameOut(1, commitment, op, name, synth_hash("tx/invalid/target"))  # noqa: E731
    half = MAX_SUPPLY // 2
    cases: List[Tuple[str, bytes]] = [
        ("trailing byte after the last witness", enc + b"\x00"),
        ("truncated: last byte missing", enc[:-1]),
        ("truncated: witness missing entirely", enc[:off_witness]),
        ("version 0", patch(0, b"\x00\x00")),
        ("version 2", patch(0, b"\x02\x00")),
        ("n_in = 0", u16le(1) + u16le(0) + u16le(1) + out0.encode()),
        ("n_out = 0", u16le(1) + u16le(1) + in0.encode() + u16le(0) + w0.encode_unchecked()),
        (
            "duplicate inputs (same outpoint twice)",
            Tx(inputs=(in0, in0), outputs=(out0,), witnesses=(w0, w1)).encode_unchecked(),
        ),
        ("unknown output kind 4", patch(off_kind, b"\x04")),
        ("unknown output kind 255", patch(off_kind, b"\xff")),
        ("DATA output with len = 81", one_out(DataOut(bytes(81)))),
        ("NAME output with op = 3", one_out(name_out(b"alice", op=3))),
        ("NAME output with name_len = 2", one_out(name_out(b"ab"))),
        ("NAME output with name_len = 33", one_out(name_out(b"a" * 33))),
        ("NAME output with an upper-case letter in the name", one_out(name_out(b"Alice"))),
        ("NAME output with a dot in the name", one_out(name_out(b"al.ce"))),
        ("NAME output with a leading hyphen", one_out(name_out(b"-alice"))),
        ("NAME output with a trailing hyphen", one_out(name_out(b"alice-"))),
        ("NAME output with a double hyphen", one_out(name_out(b"al--ce"))),
        ("PAY value = MAX_SUPPLY + 1", one_out(PayOut(MAX_SUPPLY + 1, commitment))),
        ("NAME_COMMIT value = 2^64 - 1", one_out(NameCommitOut(2**64 - 1, commitment, commitment))),
        (
            "sum of output values = MAX_SUPPLY + 1",
            Tx(
                inputs=(in0,),
                outputs=(PayOut(half, commitment), PayOut(half + 1, commitment)),
                witnesses=(w0,),
            ).encode_unchecked(),
        ),
        (
            "policy_len = 4539",
            Tx(
                inputs=(in0,),
                outputs=(out0,),
                witnesses=(Witness(policy=synth("tx/invalid/policy4539", 4539), branch=0, preimage=None, auths=(auth0,)),),
            ).encode_unchecked(),
        ),
        ("has_preimage = 2", patch(off_has_preimage, b"\x02")),
        ("has_preimage = 255", patch(off_has_preimage, b"\xff")),
        ("sighash_flag = 0x00", patch(off_flag, b"\x00")),
        ("sighash_flag = 0x04", patch(off_flag, b"\x04")),
        ("sighash_flag = 0x80", patch(off_flag, b"\x80")),
        ("sighash_flag = 0x84", patch(off_flag, b"\x84")),
        ("sighash_flag = 0x41", patch(off_flag, b"\x41")),
        (
            "SINGLE (0x03) on input 1 with n_out = 1",
            Tx(
                inputs=(in0, in1),
                outputs=(out0,),
                witnesses=(w0, Witness(policy_bytes, 0, None, (with_flag(0x03),))),
            ).encode_unchecked(),
        ),
        (
            "SINGLE|ANYONECANPAY (0x83) on input 1 with n_out = 1",
            Tx(
                inputs=(in0, in1),
                outputs=(out0,),
                witnesses=(w0, Witness(policy_bytes, 0, None, (with_flag(0x83),))),
            ).encode_unchecked(),
        ),
        ("key bundle profile 0x02 inside an Auth", patch(off_profile, b"\x02")),
        ("key bundle profile 0x00 inside an Auth", patch(off_profile, b"\x00")),
        ("one witness too many", enc + w1.encode_unchecked()),
    ]
    assert enc[off_kind] == 0 and enc[off_has_preimage] == 0 and enc[off_flag] == 0x01 and enc[off_profile] == 0x01
    return cases


def u16le(v: int) -> bytes:
    return v.to_bytes(2, "little")


def gen_tx() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    for name, description, tx in valid_transactions():
        enc = tx.encode()
        assert decode_tx(enc) == tx
        vectors.append(
            {
                "valid": True,
                "name": name,
                "description": description,
                "version": tx.version,
                "inputs": [txin_json(i) for i in tx.inputs],
                "outputs": [txout_json(o) for o in tx.outputs],
                "witnesses": [witness_json(w) for w in tx.witnesses],
                "base": hx(tx.encode_base()),
                "size": len(enc),
                "encoding": hx(enc),
                "txid": hx(tx.txid()),
                "wtxid": hx(tx.wtxid()),
            }
        )
    for description, enc in invalid_transactions():
        vectors.append(
            {
                "valid": False,
                "name": description,
                "reason": reject_code(decode_tx, enc),
                "size": len(enc),
                "encoding": hx(enc),
            }
        )
    return document(
        "Section 5: transactions. Valid entries are well-formed encodings with txid = H('Qubiqoin/txid/v1', Base) "
        "and wtxid = H('Qubiqoin/wtxid/v1', Tx); they exercise every output kind, 1 to 3 inputs, every sighash "
        "flag value and both has_preimage values. 'Valid' means the encoding decodes under the context-free "
        "rules of section 5; the signatures are opaque synthetic bytes and do NOT verify, and no UTXO context "
        "is implied. Invalid entries are a one-input one-output baseline transaction with exactly one fault, "
        "named by 'name'; 'reason' is the reference implementation's rejection code. The reference decoder "
        "rejects at decode time everything decidable from the transaction bytes alone, including bad sighash "
        "flags, SINGLE with input index >= n_out, key bundle profile != 0x01 and malformed names; an "
        "implementation may detect those in a later validation stage, which section 1 says is not a consensus "
        "matter. "
        "The oversize case (more than 1,048,576 bytes) is covered by the unit tests, not by a vector."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-sighash.json
# ---------------------------------------------------------------------------


def sighash_case(
    name: str,
    description: str,
    inputs: Sequence[TxIn],
    outputs: Sequence[TxOut],
    spent: Sequence[TxOut],
    spent_notes: Sequence[str],
    signers: Sequence[str],
    branches: Sequence[int],
) -> Dict[str, Any]:
    dom = domain(DEVNET.chain_id, PLACEHOLDER_GENESIS_HASH)
    tx = base_only_tx(inputs, outputs)
    cases: List[Dict[str, Any]] = []
    for i in range(len(inputs)):
        kid = synth_key_id(signers[i])
        for flag in VALID_SIGHASH_FLAGS:
            entry: Dict[str, Any] = {
                "input_index": i,
                "sighash_flag": flag,
                "flag_name": FLAG_NAMES[flag],
                "branch": branches[i],
                "key_id": hx(kid),
            }
            try:
                p = sighash_preimage(dom, tx, spent, i, flag, branches[i])
            except ValidationError as exc:
                entry.update({"valid": False, "reason": exc.code})
            else:
                m = sighash_message(dom, tx, spent, i, flag, branches[i])
                entry.update({"valid": True, "P": hx(p), "M": hx(m), "A": hx(auth_message(m, kid))})
            cases.append(entry)
    return {
        "name": name,
        "description": description,
        "chain_id": DEVNET.chain_id,
        "genesis_hash": hx(PLACEHOLDER_GENESIS_HASH),
        "genesis_hash_note": "placeholder, not a real genesis: the 32 bytes 00 01 .. 1f",
        "domain": hx(dom),
        "version": tx.version,
        "inputs": [txin_json(t) for t in inputs],
        "outputs": [txout_json(o) for o in outputs],
        "base": hx(tx.encode_base()),
        "txid": hx(tx.txid()),
        "spent": [dict(txout_json(s), note=note) for s, note in zip(spent, spent_notes)],
        "signer_bundle_labels": list(signers),
        "cases": cases,
    }


def gen_sighash() -> Dict[str, Any]:
    alice = single_owner_policy("alice").commitment()
    bob = single_owner_policy("bob").commitment()
    carol = single_owner_policy("carol").commitment()
    inputs = (
        TxIn(synth_hash("sighash/prev/0"), 0),
        TxIn(payout_txid(synth_hash("sighash/parent"), 1234), 3),
        TxIn(synth_hash("sighash/prev/2"), 1),
    )
    spent = (
        PayOut(7 * COIN, alice),
        PayOut(123_456_789, bob),
        NameOut(COIN, carol, 0, b"alice", synth_hash("sighash/old-target"), synth_hash("sighash/salt")),
    )
    spent_notes = (
        "ordinary PAY output",
        "reward output (payout 3 of the block at height 1234), encoded as a PAY output per section 6.2",
        "NAME output (a name record being updated)",
    )
    outputs3 = (
        PayOut(5 * COIN, bob),
        DataOut(b"sighash vector"),
        NameOut(COIN, bob, 1, b"alice", synth_hash("sighash/new-target")),
    )
    vectors = [
        sighash_case(
            "three-inputs-three-outputs",
            "M and A for every input under each of the six flags. P is the exact preimage of M (section 6.2); "
            "M = H('Qubiqoin/sighash/v1', P); A = HP('Qubiqoin/auth/v1', M, key_id).",
            inputs,
            outputs3,
            spent,
            spent_notes,
            ("alice", "bob", "carol"),
            (0, 0, 0),
        ),
        sighash_case(
            "three-inputs-two-outputs",
            "Same inputs with only two outputs and non-zero branch indexes: SINGLE and SINGLE|ANYONECANPAY "
            "are invalid for input 2 (input index >= n_out, section 6.1).",
            inputs,
            outputs3[:2],
            spent,
            spent_notes,
            ("alice", "bob", "carol"),
            (1, 7, 0),
        ),
    ]
    return document(
        "Section 6: signature hash. DOMAIN = HP('Qubiqoin/domain/v1', chain_id, genesis_hash) is computed from "
        "the devnet chain id and a PLACEHOLDER genesis hash (the 32 bytes 00 01 .. 1f). Each vector is one "
        "transaction Base with the outputs its inputs spend; 'cases' lists P, M and A per input and flag. "
        "key_id is the key id of the synthetic bundle named in signer_bundle_labels for that input. Witnesses "
        "are not part of the signed data, so none are given. A is the 32-byte message both signature "
        "components sign; signing itself is out of scope."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-address.json
# ---------------------------------------------------------------------------


def gen_address() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    commitments = [
        ("all zero", bytes(32)),
        ("all ff", b"\xff" * 32),
        ("00 01 .. 1f", bytes(range(32))),
        ("single-owner policy of synthetic bundle alice", single_owner_policy("alice").commitment()),
        ("single-owner policy of synthetic bundle bob", single_owner_policy("bob").commitment()),
        ("synthetic, label address/1", synth_hash("address/1")),
    ]
    for params in (MAINNET, TESTNET, DEVNET):
        for note, c in commitments:
            addr = encode_address(params.hrp, c)
            assert decode_address(addr, params.hrp) == c
            vectors.append(
                {
                    "valid": True,
                    "network": params.name,
                    "hrp": params.hrp,
                    "note": note,
                    "commitment": hx(c),
                    "address": addr,
                    "canonical": True,
                }
            )
        c = commitments[2][1]
        upper = encode_address(params.hrp, c).upper()
        assert decode_address(upper, params.hrp) == c
        vectors.append(
            {
                "valid": True,
                "network": params.name,
                "hrp": params.hrp,
                "note": "all upper case: accepted by decoders, never produced by the encoder",
                "commitment": hx(c),
                "address": upper,
                "canonical": False,
            }
        )

    c = bytes(range(32))
    good = encode_address("qbq", c)
    groups = convertbits(list(c), 8, 5, True)
    assert groups is not None
    charset = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"
    last = charset[(charset.index(good[-1]) + 1) % 32]

    def bech32_checksum_variant() -> str:
        """The same data with a Bech32 (BIP-173, constant 1) checksum instead of Bech32m."""
        from qbqref.address import _hrp_expand, _polymod  # the constant is the only difference

        data = [0] + groups
        polymod = _polymod(_hrp_expand("qbq") + data + [0, 0, 0, 0, 0, 0]) ^ 1
        checksum = [(polymod >> (5 * (5 - i))) & 31 for i in range(6)]
        return "qbq1" + "".join(charset[d] for d in data + checksum)

    letter = next(i for i, ch in enumerate(good) if i > 4 and ch.isalpha())
    invalid: List[Tuple[str, str, str]] = [
        ("mixed case: HRP upper, data lower", "qbq", "QBQ" + good[3:]),
        ("mixed case: one data character upper", "qbq", good[:letter] + good[letter].upper() + good[letter + 1 :]),
        ("wrong HRP: testnet address, mainnet expected", "qbq", encode_address("tqbq", c)),
        ("wrong HRP: mainnet address, testnet expected", "tqbq", good),
        ("wrong HRP: devnet address, mainnet expected", "qbq", encode_address("dqbq", c)),
        ("wrong HRP: bitcoin HRP", "qbq", bech32m_encode("bc", [0] + groups)),
        ("wrong type: leading 5-bit value 1", "qbq", bech32m_encode("qbq", [1] + groups)),
        ("wrong type: leading 5-bit value 31", "qbq", bech32m_encode("qbq", [31] + groups)),
        ("wrong length: 31-byte payload", "qbq", bech32m_encode("qbq", [0] + (convertbits(list(c[:31]), 8, 5, True) or []))),
        ("wrong length: 33-byte payload", "qbq", bech32m_encode("qbq", [0] + (convertbits(list(c + b"\x00"), 8, 5, True) or []))),
        ("wrong length: 20-byte payload", "qbq", bech32m_encode("qbq", [0] + (convertbits(list(c[:20]), 8, 5, True) or []))),
        ("wrong length: 51 payload groups", "qbq", bech32m_encode("qbq", [0] + groups[:-1])),
        ("wrong length: 53 payload groups", "qbq", bech32m_encode("qbq", [0] + groups + [0])),
        ("empty data part (type missing)", "qbq", bech32m_encode("qbq", [])),
        ("non-zero padding: lowest padding bit set", "qbq", bech32m_encode("qbq", [0] + groups[:-1] + [groups[-1] | 1])),
        ("non-zero padding: highest padding bit set", "qbq", bech32m_encode("qbq", [0] + groups[:-1] + [groups[-1] | 8])),
        ("bad checksum: last character changed", "qbq", good[:-1] + last),
        ("bad checksum: Bech32 (BIP-173) constant instead of Bech32m", "qbq", bech32_checksum_variant()),
        ("invalid data character 'b'", "qbq", good[:10] + "b" + good[11:]),
        ("no separator", "qbq", "qbq"),
        ("empty HRP", "qbq", "1" + good[4:]),
        ("trailing space", "qbq", good + " "),
    ]
    for note, expected_hrp, addr in invalid:
        vectors.append(
            {
                "valid": False,
                "expected_hrp": expected_hrp,
                "note": note,
                "address": addr,
                "reason": reject_code(decode_address, addr, expected_hrp),
            }
        )
    return document(
        "Section 7: addresses. address = bech32m(hrp, [0] || convertbits(commitment, 8 -> 5, pad = true)) with the "
        "BIP-350 checksum constant 0x2bc830a3. Valid entries decode to the commitment for the given HRP; "
        "'canonical' is false for accepted upper-case forms. Invalid entries must be rejected when decoded for "
        "'expected_hrp'; 'reason' is the reference implementation's rejection code."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-header.json
# ---------------------------------------------------------------------------


def header_json(h: Header) -> Dict[str, Any]:
    return {
        "version": h.version,
        "height": ds(h.height),
        "prev": hx(h.prev),
        "mmr_root": hx(h.mmr_root),
        "tx_root": hx(h.tx_root),
        "witness_root": hx(h.witness_root),
        "share_root": hx(h.share_root),
        "filter_hash": hx(h.filter_hash),
        "payout_digest": hx(h.payout_digest),
        "miner": hx(h.miner),
        "timestamp": ds(h.timestamp),
        "difficulty": ds(h.difficulty),
        "nonce": ds(h.nonce),
    }


def sample_headers() -> List[Tuple[str, Header]]:
    def synthetic(label: str, **over: Any) -> Header:
        fields: Dict[str, Any] = dict(
            version=1,
            height=1,
            prev=synth_hash(label + "/prev"),
            mmr_root=synth_hash(label + "/mmr_root"),
            tx_root=synth_hash(label + "/tx_root"),
            witness_root=synth_hash(label + "/witness_root"),
            share_root=synth_hash(label + "/share_root"),
            filter_hash=synth_hash(label + "/filter_hash"),
            payout_digest=synth_hash(label + "/payout_digest"),
            miner=synth_hash(label + "/miner"),
            timestamp=1_800_000_000,
            difficulty=1_000_000,
            nonce=0,
        )
        fields.update(over)
        return Header(**fields)

    zero = bytes(32)
    ff = b"\xff" * 32
    return [
        ("all-zero-fields-version-1", Header(1, 0, zero, zero, zero, zero, zero, zero, zero, zero, 0, 0, 0)),
        ("synthetic-height-1", synthetic("header/a")),
        ("synthetic-height-1-other-nonce", synthetic("header/a", nonce=0x0123456789ABCDEF)),
        ("signal-bits-set", synthetic("header/b", version=0xABCD0001, height=123_456, nonce=99)),
        ("all-signal-bits-set", synthetic("header/c", version=0xFFFF0001, height=2**40)),
        ("large-difficulty", synthetic("header/d", difficulty=2**100 + 12345, timestamp=2**33)),
        ("maximum-integer-fields", Header(0xFFFF0001, 2**64 - 1, ff, ff, ff, ff, ff, ff, ff, ff, 2**64 - 1, 2**128 - 1, 2**64 - 1)),
        ("devnet-genesis", genesis_header(DEVNET, GENESIS_TIME, DEVNET_INITIAL_DIFFICULTY)),
        ("testnet-genesis", genesis_header(TESTNET, GENESIS_TIME, TESTNET_INITIAL_DIFFICULTY)),
    ]


def gen_header() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    for name, h in sample_headers():
        enc = h.encode()
        assert len(enc) == 300 and decode_header(enc) == h
        entry: Dict[str, Any] = {"valid": True, "name": name}
        entry.update(header_json(h))
        entry.update(
            {
                "encoding": hx(enc),
                "pow_hash": hx(h.pow_hash()),
                "block_hash": hx(h.block_hash()),
            }
        )
        vectors.append(entry)
    good = sample_headers()[1][1]
    enc = good.encode()
    invalid = [
        ("299 bytes (last byte missing)", enc[:-1]),
        ("301 bytes (one trailing byte)", enc + b"\x00"),
        ("empty", b""),
        ("version 0", u32(0) + enc[4:]),
        ("version 2", u32(2) + enc[4:]),
        ("version 0x00010000 (signal bit only, low 16 bits zero)", u32(0x00010000) + enc[4:]),
        ("version 0x00000101", u32(0x0101) + enc[4:]),
    ]
    for name, data in invalid:
        vectors.append({"valid": False, "name": name, "reason": reject_code(decode_header, data), "encoding": hx(data)})
    return document(
        "Section 8.1: the 300-byte header. pow_hash = H('Qubiqoin/header/pow', first 292 bytes); "
        "block_hash = H('Qubiqoin/block', all 300 bytes). The two entries 'synthetic-height-1' and "
        "'synthetic-height-1-other-nonce' differ only in the nonce and share one pow_hash. Proof of work is not "
        "checked: these headers are encoding vectors, not mined blocks. 'devnet-genesis' and 'testnet-genesis' "
        "are the section 13 genesis headers of ref-genesis.json (genesis time 1796342400, initial difficulty "
        "200 and 20000000). Invalid entries must be rejected (length, or version & 0xFFFF != 1)."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-block.json
# ---------------------------------------------------------------------------


def gen_block() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    txs_all = [tx for _, _, tx in valid_transactions()]
    share_pool = [h for _, h in sample_headers()][1:5]

    def block_header(shares: Sequence[Header], txs: Sequence[Tx], **over: Any) -> Header:
        fields: Dict[str, Any] = dict(
            version=1,
            height=1000,
            prev=synth_hash("block/prev"),
            mmr_root=synth_hash("block/mmr_root"),
            tx_root=tx_root([t.txid() for t in txs]),
            witness_root=witness_root([t.wtxid() for t in txs]),
            share_root=share_root([header_block_hash(s.encode_unchecked()) for s in shares]),
            filter_hash=synth_hash("block/filter_hash"),
            payout_digest=synth_hash("block/payout_digest"),
            miner=single_owner_policy("alice").commitment(),
            timestamp=1_800_000_600,
            difficulty=1_000_000,
            nonce=7,
        )
        fields.update(over)
        return Header(**fields)

    two_shares = tuple(sorted(share_pool[:2], key=lambda s: s.block_hash()))
    two_txs = (txs_all[0], txs_all[3])
    valid_blocks = [
        ("empty-body", "no shares, no transactions: 308 bytes", Block(block_header((), ()), (), ())),
        (
            "two-shares-two-transactions",
            "two share headers (from ref-header.json) and the transactions 'one-input-pay' and 'name-update' of ref-tx.json",
            Block(block_header(two_shares, two_txs), two_shares, two_txs),
        ),
    ]
    for name, note, block in valid_blocks:
        enc = block.encode()
        assert decode_block(enc) == block
        check_block_commitments(block)
        vectors.append(
            {
                "valid": True,
                "name": name,
                "note": note,
                "header": hx(block.header.encode()),
                "block_hash": hx(block.header.block_hash()),
                "n_shares": len(block.shares),
                "share_block_hashes": [hx(s.block_hash()) for s in block.shares],
                "n_txs": len(block.txs),
                "tx_sizes": [len(t.encode()) for t in block.txs],
                "txids": [hx(t.txid()) for t in block.txs],
                "wtxids": [hx(t.wtxid()) for t in block.txs],
                "tx_root": hx(block.header.tx_root),
                "witness_root": hx(block.header.witness_root),
                "share_root": hx(block.header.share_root),
                "size": len(enc),
                "encoding": hx(enc),
            }
        )

    empty = valid_blocks[0][2]
    empty_enc = empty.encode()
    head = empty.header.encode()
    tx = txs_all[0]
    tx_enc = tx.encode()
    one_tx_head = block_header((), (tx,)).encode() + u32(0) + u32(1)
    many = sorted((Header(1, 5, *[synth_hash(f"block/many/{i}/{j}") for j in range(8)], 1_800_000_000, 1000, i) for i in range(257)), key=lambda s: s.block_hash())
    a, b = two_shares
    bad_share = Header(2, 5, *[synth_hash(f"block/bad-share/{j}") for j in range(8)], 1_800_000_000, 1000, 0)
    invalid = [
        ("trailing byte after the transaction list", empty_enc + b"\x00"),
        ("truncated: last byte missing", empty_enc[:-1]),
        ("truncated: only the 300-byte header", head),
        ("n_shares = 257 (257 distinct ascending share headers)", Block(block_header(many, ()), tuple(many), ()).encode_unchecked()),
        ("shares not ascending by block_hash", Block(block_header((b, a), ()), (b, a), ()).encode_unchecked()),
        ("duplicate share", Block(block_header((a, a), ()), (a, a), ()).encode_unchecked()),
        ("share header with version 2", Block(block_header((bad_share,), ()), (bad_share,), ()).encode_unchecked()),
        ("block header with version 0", Block(block_header((), (), version=0), (), ()).encode_unchecked()),
        ("n_txs = 1 but no transaction follows", head + u32(0) + u32(1)),
        ("transaction length prefix = 1,048,577", one_tx_head + u32(1_048_577)),
        ("transaction length prefix one less than the transaction that follows", one_tx_head + u32(len(tx_enc) - 1) + tx_enc),
        ("transaction length prefix one more than the transaction that follows", one_tx_head + u32(len(tx_enc) + 1) + tx_enc),
    ]
    for name, data in invalid:
        vectors.append({"valid": False, "name": name, "reason": reject_code(decode_block, data), "size": len(data), "encoding": hx(data)})
    return document(
        "Section 8.5: block encoding. Block = Header || u32 n_shares || Header[n_shares] || u32 n_txs || "
        "(u32 len || Tx)[n_txs]. Valid entries decode and their tx_root, witness_root and share_root match the "
        "body; they are ENCODING vectors only: proof of work, mmr_root, filter_hash, payout_digest, share "
        "crediting and transaction validity against a UTXO set are not meaningful here (those header fields are "
        "synthetic). Invalid entries must be rejected by a strict decoder; each has one fault, named by 'name'. "
        "The oversize case (more than 4,194,304 bytes) is covered by the unit tests, not by a vector."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-merkle.json
# ---------------------------------------------------------------------------


def gen_merkle() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    leaves = [synth_hash(f"merkle/leaf/{i}") for i in range(8)]
    for n in (0, 1, 2, 3, 4, 5, 6, 7, 8):
        vectors.append(
            {
                "type": "tx_root",
                "tag": "Qubiqoin/txroot",
                "leaf_count": n,
                "leaves": [hx(x) for x in leaves[:n]],
                "root": hx(tx_root(leaves[:n])),
            }
        )
    for n in (0, 1, 2, 3, 5, 8):
        vectors.append(
            {
                "type": "witness_root",
                "tag": "Qubiqoin/witnessroot",
                "leaf_count": n,
                "leaves": [hx(x) for x in leaves[:n]],
                "root": hx(witness_root(leaves[:n])),
            }
        )
    # A realistic pair: roots over the txids / wtxids of the valid transactions of ref-tx.json.
    txs = [tx for _, _, tx in valid_transactions()][:3]
    vectors.append(
        {
            "type": "tx_root",
            "tag": "Qubiqoin/txroot",
            "note": "txids of the first three valid transactions of ref-tx.json, in that order",
            "leaf_count": 3,
            "leaves": [hx(t.txid()) for t in txs],
            "root": hx(tx_root([t.txid() for t in txs])),
        }
    )
    vectors.append(
        {
            "type": "witness_root",
            "tag": "Qubiqoin/witnessroot",
            "note": "wtxids of the first three valid transactions of ref-tx.json, in that order",
            "leaf_count": 3,
            "leaves": [hx(t.wtxid()) for t in txs],
            "root": hx(witness_root([t.wtxid() for t in txs])),
        }
    )

    headers = [h for _, h in sample_headers()][1:5]
    share_hashes = sorted(h.block_hash() for h in headers)
    for n in (0, 1, 2, 4):
        chosen = share_hashes[:n]
        by_hash = {h.block_hash(): h for h in headers}
        vectors.append(
            {
                "type": "share_root",
                "note": "share headers taken from ref-header.json, ordered strictly ascending by block_hash (section 8.5)",
                "n_shares": n,
                "share_headers": [hx(by_hash[x].encode()) for x in chosen],
                "share_block_hashes": [hx(x) for x in chosen],
                "root": hx(share_root(chosen)),
            }
        )

    owners = [single_owner_policy(label).commitment() for label in ("alice", "bob", "carol")]
    payout_sets: List[List[Tuple[bytes, int]]] = [
        [],
        [(owners[0], 1)],
        [(owners[0], 5 * COIN), (owners[1], 123_456_789), (owners[2], 2**64 - 1)],
        [(owners[1], 7), (owners[0], 7)],
    ]
    for payouts in payout_sets:
        vectors.append(
            {
                "type": "payout_digest",
                "n": len(payouts),
                "payouts": [{"owner": hx(o), "value": ds(v)} for o, v in payouts],
                "digest": hx(payout_digest(payouts)),
            }
        )

    for filt, note in ((u32(0), "the empty filter u32(0)"), (build_filter(leaves[:3], synth_hash("merkle/prev"), 9), "a 3-element filter (parent hash synth merkle/prev, height 9)")):
        vectors.append({"type": "filter_hash", "note": note, "filter": hx(filt), "hash": hx(filter_hash(filt))})

    return document(
        "Section 8.5: Merkle roots and body commitments. tx_root / witness_root: no leaves -> H(T + '/empty', ''); "
        "otherwise pairs are combined left to right with HP(T + '/node', l, r), an unpaired last node is "
        "promoted unchanged, and root = HP(T, r, u64(leaf count)). share_root = H('Qubiqoin/shares', u32(n) || "
        "block hashes). payout_digest = H('Qubiqoin/payouts', u32(n) || (owner || u64 value)*). "
        "filter_hash = H('Qubiqoin/filter/v1', filter). Leaves are synthetic 32-byte values (labels "
        "merkle/leaf/0..7) unless a note says otherwise."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-names.json
# ---------------------------------------------------------------------------

NAME_SYNTAX_CASES: List[bytes] = [
    b"abc",
    b"a-b",
    b"a1b",
    b"123",
    b"0-0",
    b"alice",
    b"a-b-c-d",
    b"q" * 32,
    b"a23456789-123456789-123456789-12",
    b"xn-abc",
    b"",
    b"a",
    b"ab",
    b"a" * 33,
    b"Abc",
    b"abC",
    b"ABC",
    b"a.b",
    b"abc.q",
    b"a_b",
    b"a b",
    b"a\x00b",
    b"abc\n",
    "caf\u00e9".encode("utf-8"),
    "\u0430bc".encode("utf-8"),
    b"-ab",
    b"ab-",
    b"---",
    b"a--b",
    b"ab--cd",
    b"a---b",
]


class NameScenario:
    """Scripted section 9 scenario: UTXO existence, section 9 rules and section 5.2 only."""

    def __init__(self, params: NetworkParams) -> None:
        self.params = params
        self.utxo: Dict[Outpoint, UtxoEntry] = {}
        self.names: Dict[bytes, Any] = {}
        self.initial: List[Dict[str, Any]] = []
        self.steps: List[Dict[str, Any]] = []

    def fund(self, label: str, value: int, commitment: bytes, height: int) -> Outpoint:
        op = (synth_hash("names/funding/" + label), 0)
        out = PayOut(value, commitment)
        self.utxo[op] = UtxoEntry(out, height)
        self.initial.append(
            {
                "txid": hx(op[0]),
                "index": op[1],
                "created_height": ds(height),
                "is_reward": False,
                "output": hx(out.encode()),
            }
        )
        return op

    def step(
        self,
        description: str,
        height: int,
        inputs: Sequence[Outpoint],
        outputs: Sequence[TxOut],
        expect: str,
        reason: Optional[str] = None,
    ) -> bytes:
        tx = base_only_tx([TxIn(*op) for op in inputs], outputs)
        ctx = BlockContext(height=height, mtp=0, params=self.params, domain=bytes(32))
        got_reason: Optional[str] = None
        fee: Optional[int] = None
        try:
            result = validate_tx(tx, self.utxo, self.names, ctx, check_witnesses=False)
        except ValidationError as exc:
            got, got_reason = "reject", exc.code
        else:
            got = "accept"
            fee = result.fee
        if got != expect or got_reason != reason:
            raise AssertionError(f"scenario step {len(self.steps) + 1} ({description}): expected {expect}/{reason}, got {got}/{got_reason}")
        spends = []
        for op in inputs:
            entry = self.utxo.get(op)
            spends.append(
                {
                    "txid": hx(op[0]),
                    "index": op[1],
                    "created_height": ds(entry.height) if entry else None,
                    "output": hx(entry.output.encode()) if entry else None,
                }
            )
        if got == "accept":
            self.utxo, self.names = result.utxo, result.names
        self.steps.append(
            {
                "step": len(self.steps) + 1,
                "description": description,
                "height": ds(height),
                "base": hx(tx.encode_base()),
                "txid": hx(tx.txid()),
                "spends": spends,
                "outputs": [txout_json(o) for o in outputs],
                "expect": expect,
                "reason": reason,
                "fee": ds(fee) if fee is not None else None,
                "records_after": [
                    {
                        "name": hx(n),
                        "name_ascii": n.decode("ascii"),
                        "outpoint_txid": hx(r.outpoint[0]),
                        "outpoint_index": r.outpoint[1],
                        "expiry": ds(r.expiry),
                        "registered": ds(r.registered),
                        "active": r.is_active(height),
                        "live": r.is_live(height, self.params.grace),
                    }
                    for n, r in sorted(self.names.items())
                ],
            }
        )
        return tx.txid()


def name_scenario() -> Dict[str, Any]:
    p = DEVNET
    q = COIN
    a = single_owner_policy("alice").commitment()
    b = single_owner_policy("bob").commitment()
    c = single_owner_policy("carol").commitment()
    t1, t2, t3 = (synth_hash(f"names/target/{i}") for i in (1, 2, 3))
    salt = [synth_hash(f"names/salt/{i}") for i in range(10)]
    s = NameScenario(p)
    f = [s.fund(f"f{i}", 100 * q, owner, 1) for i, owner in enumerate([a, b, a, c, a, a, a, b])]
    small = 10_000  # an ordinary fee of 0.0001 QBQ

    def commit(name: bytes, salt_: bytes, owner: bytes, target: bytes, value: int) -> NameCommitOut:
        # The NAME_COMMIT output is controlled by the future owner: committer = owner.
        return NameCommitOut(value, owner, commit_hash(name, salt_, owner, target, owner))

    def reg(name: bytes, owner: bytes, target: bytes, salt_: bytes, value: int = q) -> NameOut:
        return NameOut(value, owner, 0, name, target, salt_)

    def upd(name: bytes, owner: bytes, target: bytes, value: int = q) -> NameOut:
        return NameOut(value, owner, 1, name, target)

    def ren(name: bytes, owner: bytes, target: bytes, value: int = q) -> NameOut:
        return NameOut(value, owner, 2, name, target)

    # Height 2 and 3: commitments.
    t = s.step("alice commits to 'alice' (owner alice)", 2, [f[0]], [commit(b"alice", salt[1], a, t1, q), PayOut(99 * q - small, a)], "accept")
    commit_a, ch_a = (t, 0), (t, 1)
    copied = commit(b"alice", salt[1], a, t1, q).commit_hash
    t = s.step(
        "bob copies the 32 bytes of alice's commit_hash into a NAME_COMMIT output he controls",
        2,
        [f[7]],
        [NameCommitOut(q, b, copied), PayOut(99 * q - small, b)],
        "accept",
    )
    copy_b, ch_copy = (t, 0), (t, 1)
    t = s.step("bob commits to 'alice' (owner bob)", 2, [f[1]], [commit(b"alice", salt[2], b, t2, q), PayOut(99 * q - small, b)], "accept")
    commit_b, ch_b = (t, 0), (t, 1)
    t = s.step("carol commits to 'alice' (owner carol)", 2, [f[3]], [commit(b"alice", salt[5], c, t3, q), PayOut(99 * q - small, c)], "accept")
    commit_c, ch_c = (t, 0), (t, 1)
    t = s.step("alice commits to 'abc' (owner alice)", 3, [f[2]], [commit(b"abc", salt[3], a, t1, 60 * q), PayOut(40 * q - small, a)], "accept")
    commit_abc = (t, 0)

    # REGISTER rules.
    s.step("register before QID_OPEN_HEIGHT (h = 4 < 5), commit age 2", 4, [commit_a, ch_a], [reg(b"alice", a, t1, salt[1]), PayOut(98 * q - small, a)], "reject", "register-before-open-height")
    s.step("register without spending any NAME_COMMIT", 5, [ch_a], [reg(b"alice", a, t1, salt[1]), PayOut(97 * q - small, a)], "reject", "register-no-matching-commit")
    s.step("register for owner bob using the commit made for owner alice", 5, [commit_a, ch_a], [reg(b"alice", b, t1, salt[1]), PayOut(98 * q - small, a)], "reject", "register-no-matching-commit")
    s.step("register with target t2 using the commit made for target t1", 5, [commit_a, ch_a], [reg(b"alice", a, t2, salt[1]), PayOut(98 * q - small, a)], "reject", "register-no-matching-commit")
    s.step("register with owner and target exchanged", 5, [commit_a, ch_a], [reg(b"alice", t1, a, salt[1]), PayOut(98 * q - small, a)], "reject", "register-no-matching-commit")
    s.step("bob registers 'alice' for owner alice with his own target from his copy of the commit_hash", 5, [copy_b, ch_copy], [reg(b"alice", a, t2, salt[1]), PayOut(98 * q - small, b)], "reject", "register-no-matching-commit")
    s.step("bob registers exactly alice's registration from his copy of the commit_hash", 5, [copy_b, ch_copy], [reg(b"alice", a, t1, salt[1]), PayOut(98 * q - small, b)], "reject", "register-no-matching-commit")
    s.step("bob registers 'alice' for himself from his copy of the commit_hash", 5, [copy_b, ch_copy], [reg(b"alice", b, t2, salt[1]), PayOut(98 * q - small, b)], "reject", "register-no-matching-commit")
    s.step("register with a fee one qubit below the 1 QBQ name fee", 5, [commit_a, ch_a], [reg(b"alice", a, t1, salt[1]), PayOut(98 * q - small + 1, a)], "reject", "fee-below-name-fee")
    t = s.step("register 'alice' at h = 5 (commit age 3, fee exactly 1 QBQ): expiry 65", 5, [commit_a, ch_a], [reg(b"alice", a, t1, salt[1]), PayOut(98 * q - small, a)], "accept")
    name_a1, ch_a8 = (t, 0), (t, 1)
    t = s.step("alice commits to 'bobby' at h = 5", 5, [ch_a8], [commit(b"bobby", salt[4], a, t1, q), PayOut(97 * q - 2 * small, a)], "accept")
    commit_bobby, ch_a9 = (t, 0), (t, 1)
    s.step("bob registers 'alice' while it has a live record", 6, [commit_b, ch_b], [reg(b"alice", b, t2, salt[2]), PayOut(98 * q - small, b)], "reject", "register-name-live")
    s.step("register 'bobby' with a commit of age 1 (COMMIT_MIN = 2)", 6, [commit_bobby, ch_a9], [reg(b"bobby", a, t1, salt[4]), PayOut(96 * q - 2 * small, a)], "reject", "register-commit-too-young")
    t = s.step("register 'bobby' with a commit of age 2", 7, [commit_bobby, ch_a9], [reg(b"bobby", a, t1, salt[4]), PayOut(96 * q - 2 * small, a)], "accept")

    # UPDATE rules.
    t = s.step("update 'alice' by spending its record: new owner bob, new target; expiry stays 65", 10, [name_a1], [upd(b"alice", b, t2)], "accept")
    name_a2 = (t, 0)
    s.step("spend the live record without a NAME output", 11, [name_a2], [PayOut(q, b)], "reject", "name-record-spent-without-name-output")
    s.step("two NAME outputs in one transaction", 11, [name_a2, ch_b], [upd(b"alice", b, t2), upd(b"alice", c, t3), PayOut(98 * q - small, b)], "reject", "name-multiple-outputs")
    s.step("op = 1 without spending the record", 11, [ch_b], [upd(b"alice", b, t2), PayOut(98 * q - small, b)], "reject", "name-op-without-record")
    s.step("op = 1 for a different name than the spent record", 11, [name_a2], [upd(b"alicia", b, t2)], "reject", "name-op-without-record")
    s.step("op = 1 spending the previous (already spent) record outpoint", 11, [name_a1], [upd(b"alice", b, t2)], "reject", "input-missing")

    # RENEW rules.
    t = s.step("renew 'alice' at h = 12: new_expiry = 65 + 60 = 125, 125 - 12 = 113 <= 120", 12, [name_a2, ch_b], [ren(b"alice", b, t2), PayOut(98 * q - small, b)], "accept")
    name_a3, ch_b2 = (t, 0), (t, 1)
    s.step("renew again at h = 13: new_expiry 185, 185 - 13 = 172 > 120", 13, [name_a3, ch_b2], [ren(b"alice", b, t2), PayOut(97 * q - small, b)], "reject", "renew-exceeds-cap")
    s.step("renew again at h = 64: 185 - 64 = 121 > 120", 64, [name_a3, ch_b2], [ren(b"alice", b, t2), PayOut(97 * q - small, b)], "reject", "renew-exceeds-cap")
    t = s.step("renew again at h = 65: 185 - 65 = 120 <= 120; expiry 185", 65, [name_a3, ch_b2], [ren(b"alice", b, t2), PayOut(97 * q - small, b)], "accept")
    name_a4, ch_b3 = (t, 0), (t, 1)

    # Grace period (expiry 185, live through 205).
    s.step("update during grace (h = 186 > expiry 185)", 186, [name_a4], [upd(b"alice", b, t3)], "reject", "update-record-not-active")
    s.step("renew during grace with zero fee", 186, [name_a4], [ren(b"alice", b, t2)], "reject", "fee-below-name-fee")
    t = s.step("renew during grace at h = 186: new_expiry = max(185, 186) + 60 = 246", 186, [name_a4, ch_b3], [ren(b"alice", b, t2), PayOut(96 * q - small, b)], "accept")
    name_a5, ch_b4 = (t, 0), (t, 1)

    # End of life (expiry 246, live through 266).
    s.step("spend the record without a NAME output at the last live height 266", 266, [name_a5], [PayOut(q, b)], "reject", "name-record-spent-without-name-output")
    s.step("carol registers 'alice' at the last live height 266", 266, [commit_c, ch_c], [reg(b"alice", c, t3, salt[5]), PayOut(98 * q - small, c)], "reject", "register-name-live")
    s.step("update after grace (h = 267)", 267, [name_a5], [upd(b"alice", b, t2)], "reject", "update-record-not-active")
    s.step("renew after grace (h = 267)", 267, [name_a5, ch_b4], [ren(b"alice", b, t2), PayOut(95 * q - small, b)], "reject", "renew-record-not-live")
    s.step("carol registers 'alice' at h = 267 (commit age 265): expiry 327", 267, [commit_c, ch_c], [reg(b"alice", c, t3, salt[5]), PayOut(98 * q - small, c)], "accept")
    s.step("op = 1 spending the old output, which is no longer the record's outpoint", 267, [name_a5], [upd(b"alice", b, t2)], "reject", "name-op-without-record")
    s.step("the old NAME output is spent as an ordinary coin", 268, [name_a5], [PayOut(q, b)], "accept")

    # Fees by name length.
    s.step("register 'abc' (length 3) with a fee one qubit below 50 QBQ", 268, [commit_abc], [reg(b"abc", a, t1, salt[3]), PayOut(9 * q + 1, a)], "reject", "fee-below-name-fee")
    s.step("register 'abc' with a fee of exactly 50 QBQ", 268, [commit_abc], [reg(b"abc", a, t1, salt[3]), PayOut(9 * q, a)], "accept")
    t = s.step("alice commits to 'abcd'", 268, [f[4]], [commit(b"abcd", salt[6], a, t1, 20 * q), PayOut(80 * q - small, a)], "accept")
    commit_abcd = (t, 0)
    s.step("register 'abcd' (length 4) with a fee one qubit below 10 QBQ", 270, [commit_abcd], [reg(b"abcd", a, t1, salt[6]), PayOut(9 * q + 1, a)], "reject", "fee-below-name-fee")
    s.step("register 'abcd' with a fee of exactly 10 QBQ", 270, [commit_abcd], [reg(b"abcd", a, t1, salt[6]), PayOut(9 * q, a)], "accept")

    # Commit age upper bound (COMMIT_MAX = 4320).
    t = s.step("alice commits to 'old-name-1' at h = 300", 300, [f[5]], [commit(b"old-name-1", salt[7], a, t1, 2 * q), PayOut(98 * q - small, a)], "accept")
    commit_old1 = (t, 0)
    t = s.step("alice commits to 'old-name-2' at h = 300", 300, [f[6]], [commit(b"old-name-2", salt[8], a, t1, 2 * q), PayOut(98 * q - small, a)], "accept")
    commit_old2 = (t, 0)
    s.step("register 'old-name-1' with a commit of age exactly 4320", 4620, [commit_old1], [reg(b"old-name-1", a, t1, salt[7])], "accept")
    s.step("register 'old-name-2' with a commit of age 4321", 4621, [commit_old2], [reg(b"old-name-2", a, t1, salt[8])], "reject", "register-commit-too-old")

    return {
        "type": "scenario",
        "network": p.name,
        "params": {
            "qid_open_height": ds(p.qid_open_height),
            "commit_min": ds(p.commit_min),
            "commit_max": ds(p.commit_max),
            "period": ds(p.period),
            "grace": ds(p.grace),
        },
        "note": (
            "Each step offers one transaction (Base only) at the given block height against the state left by the "
            "earlier accepted steps; a rejected step leaves the state unchanged. Checked rules: section 5.1 rule 1 "
            "(inputs exist), section 9 and section 5.2 (fee >= name_fee). Witness and signature checks are out of "
            "scope for this scenario, so no witnesses are given. 'spends' lists the outputs the inputs refer to "
            "(null when the outpoint does not exist). 'records_after' is the name-record map after the step, with "
            "'active' and 'live' evaluated at the step's height. The reference implementation keeps a record that "
            "is no longer live until the name is registered again; whether such records are kept is not observable "
            "by consensus, so compare only the records marked live. 'reason' is the reference implementation's "
            "rejection code."
        ),
        "initial_utxo": s.initial,
        "steps": s.steps,
    }


def gen_names() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    for name in NAME_SYNTAX_CASES:
        err = name_syntax_error(name)
        vectors.append(
            {
                "type": "syntax",
                "name": hx(name),
                "name_text": name.decode("utf-8", "replace"),
                "length": len(name),
                "valid": err is None,
                "reason": err,
            }
        )
    owner_a = single_owner_policy("alice").commitment()
    owner_b = single_owner_policy("bob").commitment()
    salt = synth_hash("names/salt/1")
    target_1 = synth_hash("names/target/1")
    target_2 = synth_hash("names/target/2")
    # Each entry after the first differs from it in exactly one part, then
    # in the order of two parts; the last ones are edge cases.
    for name, s_, owner, target, committer in (
        (b"alice", salt, owner_a, target_1, owner_a),
        (b"alicf", salt, owner_a, target_1, owner_a),
        (b"alice", synth_hash("names/salt/2"), owner_a, target_1, owner_a),
        (b"alice", salt, owner_b, target_1, owner_a),
        (b"alice", salt, owner_a, target_2, owner_a),
        (b"alice", salt, owner_a, target_1, owner_b),
        (b"alice", salt, target_1, owner_a, owner_a),
        (b"alice", salt, owner_a, owner_a, target_1),
        (b"alice", salt, owner_a, owner_a, owner_a),
        (b"abc", salt, owner_a, target_1, owner_b),
        (b"a23456789-123456789-123456789-12", bytes(32), bytes(32), bytes(32), bytes(32)),
        (b"a23456789-123456789-123456789-12", b"\xff" * 32, b"\xff" * 32, b"\xff" * 32, b"\xff" * 32),
    ):
        vectors.append(
            {
                "type": "commit_hash",
                "name": hx(name),
                "name_text": name.decode("ascii"),
                "salt": hx(s_),
                "owner": hx(owner),
                "target": hx(target),
                "committer": hx(committer),
                "commit_hash": hx(commit_hash(name, s_, owner, target, committer)),
            }
        )
    for name in (b"alice", b"abc", b"a23456789-123456789-123456789-12"):
        vectors.append(
            {
                "type": "filter_name_element",
                "name": hx(name),
                "name_text": name.decode("ascii"),
                "element": hx(name_element(name)),
            }
        )
    for length in (3, 4, 5, 6, 16, 32):
        for op, op_name in ((0, "REGISTER"), (1, "UPDATE"), (2, "RENEW")):
            vectors.append(
                {
                    "type": "fee",
                    "name_length": length,
                    "op": op,
                    "op_name": op_name,
                    "name_fee": ds(name_fee_for_length(length) if op != 1 else 0),
                }
            )
    vectors.append(name_scenario())
    return document(
        "Section 9: Q-ID names. 'syntax' entries: accept/reject table for section 9.1. 'commit_hash' entries: "
        "HP('Qubiqoin/qid/commit/v1', name, salt, owner, target, committer) of section 9.3, where owner and target "
        "are the commitment and the target of the future NAME output and committer is the commitment of the "
        "NAME_COMMIT output that publishes the hash. 'filter_name_element' entries: "
        "H('Qubiqoin/qid/name/v1', name) (section 11). 'fee' entries: name_fee by name length and op (section "
        "9.4). The single 'scenario' entry is a scripted state-transition sequence on devnet parameters with the "
        "expected accept/reject per step."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-rewards.json
# ---------------------------------------------------------------------------


def account_json(owner: bytes, acct: Optional[Account]) -> Dict[str, Any]:
    if acct is None:
        return {"owner": hx(owner), "removed": True, "amount": None, "since": None}
    return {"owner": hx(owner), "removed": False, "amount": ds(acct.amount), "since": ds(acct.since)}


def apply_vector(
    name: str,
    note: str,
    state: RewardState,
    height: int,
    difficulty: int,
    inflow: int,
    shares: Sequence[Tuple[bytes, int]],
    payout_interval: int,
) -> Tuple[Dict[str, Any], RewardState]:
    fx = apply_rewards(state, height, difficulty, inflow, shares, payout_interval)
    after = commit_effects(state, fx)
    paid = sum(p.value for p in fx.payouts)
    assert state.pool + state.total_accounts() + inflow == after.pool + after.total_accounts() + paid
    vector = {
        "type": "apply",
        "name": name,
        "note": note,
        "height": ds(height),
        "difficulty": ds(difficulty),
        "inflow": ds(inflow),
        "payout_interval": ds(payout_interval),
        "pool_in": ds(state.pool),
        "accounts_in": [
            {"owner": hx(o), "amount": ds(acct.amount), "since": ds(acct.since)} for o, acct in sorted(state.accounts.items())
        ],
        "shares": [{"owner": hx(o), "weight": ds(w)} for o, w in shares],
        "expected": {
            "pool": ds(fx.pool),
            "credited": ds(fx.credited),
            "touched_accounts": [account_json(o, acct) for o, acct in fx.accounts],
            "payouts": [{"owner": hx(p.owner), "value": ds(p.value)} for p in fx.payouts],
            "payout_digest": hx(payout_digest([(p.owner, p.value) for p in fx.payouts])),
            "accounts_after": [
                {"owner": hx(o), "amount": ds(acct.amount), "since": ds(acct.since)} for o, acct in sorted(after.accounts.items())
            ],
        },
    }
    return vector, after


def gen_rewards() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    for h in (0, 1, 2, 2_099_999, 2_100_000, 2_100_001, 4_200_000, 4_200_001, 58_800_000, 58_800_001, 60_899_999, 60_900_000, 60_900_001, 134_400_000, 134_400_001, 2**32, 2**63, 2**64 - 1):
        vectors.append({"type": "subsidy", "height": ds(h), "subsidy": ds(subsidy(h))})
    for h in (0, 1, 2, 1000, 2_100_000, 2_100_001, 4_200_000, 10_000_000, 60_899_999, 60_900_000, 60_900_001, 134_400_001, 2**63, 2**64 - 1):
        vectors.append({"type": "issued_through", "height": ds(h), "issued": ds(issued_through(h))})

    mul_div_cases = [
        (0, 0, 0, "c = 0"),
        (5, 7, 0, "c = 0"),
        (2**64 - 1, 2**128 - 1, 0, "c = 0 with maximal a and b"),
        (10, 3, 4, "plain"),
        (10, 4, 4, "b = c"),
        (0, 3, 4, "a = 0"),
        (500_000_000, 1000, 256_000, "pool / 256"),
        (2**64 - 1, 2**63 - 1, 1, "largest product without shifting"),
        (100, 2**63 - 1, 2**63 - 1, "b and c just below 2^63: no shift"),
        (7, 2**63 - 1, 3, "b just below 2^63: no shift"),
        (7, 2**63, 3, "b = 2^63: one shift, c becomes 1"),
        (7, 2**63, 1, "b = 2^63, c = 1: shifting zeroes c"),
        (7, 2**64, 3, "two shifts zero c"),
        (2**64 - 1, 10, 2**63, "c = 2^63: one shift, b becomes 5"),
        (1000, 2**63, 2**63, "b = c = 2^63"),
        (7, 2**127, 2**60, "65 shifts zero c"),
        (2**64 - 1, 2**128 - 1, 1, "maximal b, c = 1: shifting zeroes c"),
        (1000, 2**128 - 1, 2**128 - 1, "b = c = 2^128 - 1"),
        (1000, 2**127, 2**128 - 1, "b = 2^127, c = 2^128 - 1"),
        (1000, 3 * 2**100, 5 * 2**100, "b and c shifted by 40"),
        (2**64 - 1, 2**128 - 1, 2**128 - 1, "everything maximal"),
        (123_456_789_012, 4_000_000, 256_000_000, "weight 4d against 8*32*d"),
        (2**64 - 1, 2**63 - 1, 2**63 - 1, "a maximal, b = c just below 2^63"),
    ]
    for a, b, c, note in mul_div_cases:
        vectors.append({"type": "mul_div", "note": note, "a": ds(a), "b": ds(b), "c": ds(c), "result": ds(mul_div(a, b, c))})

    owner = lambda label: single_owner_policy(label).commitment()  # noqa: E731
    alice, bob, carol, dave = owner("alice"), owner("bob"), owner("carol"), owner("dave")
    d = 1_000_000
    singles = [
        ("first-block-own-share", "empty state, height 1, only the block's own header (weight d)", RewardState(), 1, d, subsidy(1), [(alice, d)], 360),
        ("own-share-plus-shares", "own header first, then three shares of other miners", RewardState(pool=10**12), 10, d, subsidy(10) + 777, [(alice, d), (bob, d), (carol, d), (bob, d)], 360),
        ("weight-capped-at-4d", "weights above 4*d are capped", RewardState(pool=10**12), 10, d, 0, [(alice, 4 * d), (bob, 5 * d), (carol, 2**128 - 1)], 360),
        ("difficulty-zero-treated-as-one", "d = max(1, difficulty)", RewardState(pool=10**9), 10, 0, 0, [(alice, 1), (bob, 4), (carol, 5)], 360),
        ("zero-credit-creates-no-account", "pool too small for any credit: no account is created", RewardState(pool=100), 10, d, 0, [(alice, d)], 360),
        ("credits-exceed-pool-scaled", "100 shares of weight 4d: credits sum to more than the pool and are scaled", RewardState(pool=64_000_123), 10, d, 0, [(owner(f"scaled/{i % 7}"), 4 * d) for i in range(100)], 360),
        (
            "existing-account-keeps-since",
            "an account with a prior credit keeps its 'since'",
            RewardState(pool=10**10, accounts={alice: Account(amount=5, since=3)}),
            10,
            d,
            0,
            [(alice, d), (bob, d)],
            360,
        ),
        (
            "payout-not-yet-due",
            "h = since + interval - 1: not paid",
            RewardState(pool=0, accounts={alice: Account(amount=50, since=10), bob: Account(amount=60, since=11)}),
            369,
            d,
            0,
            [],
            360,
        ),
        (
            "payout-due",
            "h = since + interval: alice is paid in full and removed, bob is not due",
            RewardState(pool=0, accounts={alice: Account(amount=50, since=10), bob: Account(amount=60, since=11)}),
            370,
            d,
            0,
            [],
            360,
        ),
        (
            "payout-includes-same-block-credit",
            "an account credited and paid in the same block is paid its updated balance",
            RewardState(pool=256_000_000, accounts={alice: Account(amount=50, since=10)}),
            370,
            d,
            0,
            [(alice, d), (bob, d)],
            360,
        ),
        (
            "height-below-interval-no-payout",
            "h < payout_interval: nothing is paid even with since = 0",
            RewardState(pool=0, accounts={alice: Account(amount=50, since=0)}),
            359,
            d,
            0,
            [],
            360,
        ),
        (
            "payout-order-since-then-owner",
            "due accounts are ordered by (since, owner)",
            RewardState(
                pool=0,
                accounts={
                    alice: Account(amount=1, since=7),
                    bob: Account(amount=2, since=5),
                    carol: Account(amount=3, since=7),
                    dave: Account(amount=4, since=6),
                },
            ),
            400,
            d,
            0,
            [],
            360,
        ),
        (
            "more-than-64-due-accounts",
            "70 due accounts: only the first 64 by (since, owner) are paid",
            RewardState(pool=0, accounts={owner(f"many/{i}"): Account(amount=1000 + i, since=i % 3) for i in range(70)}),
            500,
            d,
            0,
            [(alice, d)],
            360,
        ),
        ("extreme-difficulty", "difficulty (2^128 - 1) / 64 and a share of weight 2^128 - 1", RewardState(pool=(2**64 - 1) // 2), 1, (2**128 - 1) // 64, 0, [(alice, (2**128 - 1) // 64), (bob, 2**128 - 1)], 360),
        ("maximal-difficulty-saturation", "difficulty 2^128 - 1: 4*d and 8*32*d saturate at 2^128 - 1 as upstream", RewardState(pool=(2**64 - 1) // 2), 1, 2**128 - 1, 0, [(alice, 2**128 - 1), (bob, 2**128 - 1), (carol, 1)], 360),
        ("devnet-interval", "devnet payout interval 4", RewardState(pool=5 * 10**9, accounts={alice: Account(amount=10, since=1), bob: Account(amount=20, since=2)}), 5, 1000, subsidy(5), [(carol, 1000), (alice, 1000)], 4),
    ]
    for name, note, state, h, diff, inflow, shares, interval in singles:
        vec, _ = apply_vector(name, note, state, h, diff, inflow, shares, interval)
        vectors.append(vec)

    # A short chain on the devnet interval: each block's input state is the previous block's output state.
    rng = DetRng("rewards/chain")
    miners = [alice, bob, carol, dave]
    state = RewardState()
    for h in range(1, 13):
        diff = 1000 + 37 * h
        shares = [(rng.choice(miners), diff)]
        for _ in range(rng.randint(0, 5)):
            shares.append((rng.choice(miners), diff))
        fees = rng.randint(0, 50_000)
        vec, state = apply_vector(
            f"chain-block-{h}",
            "consecutive devnet blocks; state carried from the previous chain-block vector",
            state,
            h,
            diff,
            subsidy(h) + fees,
            shares,
            4,
        )
        vectors.append(vec)

    parent = synth_hash("rewards/parent")
    payouts = [(alice, 5 * COIN), (bob, 123_456_789), (carol, 1)]
    for p_hash, height in ((parent, 1234), (parent, 1235), (bytes(32), 1), (synth_hash("rewards/other-parent"), 1234)):
        txid = payout_txid(p_hash, height)
        vectors.append(
            {
                "type": "payout_outpoints",
                "parent_hash": hx(p_hash),
                "height": ds(height),
                "payouts": [{"owner": hx(o), "value": ds(v)} for o, v in payouts],
                "payout_txid": hx(txid),
                "outputs": [
                    {
                        "outpoint_txid": hx(txid),
                        "outpoint_index": j,
                        "output": hx(PayOut(v, o).encode()),
                        "is_reward": True,
                        "created_height": ds(height),
                    }
                    for j, (o, v) in enumerate(payouts)
                ],
                "payout_digest": hx(payout_digest(payouts)),
            }
        )

    return document(
        "Section 10: rewards and supply. 'subsidy' and 'issued_through' entries cover the emission schedule "
        "(total 2,099,999,972,700,000; last non-zero subsidy at height 60,900,000). 'mul_div' entries: "
        "mul_div(a: u64, b: u128, c: u128). 'apply' entries: one block's reward application (steps 1 to 5) from "
        "the given pool and accounts; 'shares' lists (miner commitment, weight) with the block's own header "
        "first; 'expected.touched_accounts' is the new state of every account the block changed, ordered by "
        "owner; 'expected.accounts_after' is the complete account map after the block. The 'chain-block-N' "
        "entries form one sequence. 'payout_outpoints' entries: outpoint = (HP('Qubiqoin/payout/v1', parent, "
        "u64(h)), j) with j the zero-based payout index, output = PAY{value, owner}."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-difficulty.json
# ---------------------------------------------------------------------------


RESEARCH_VECTORS = Path(__file__).resolve().parents[2] / "docs" / "research" / "difficulty-adjustment-vectors.json"


def lowest_valid_timestamp(timestamps: Sequence[int]) -> int:
    """Section 8.2 rules 2 and 2a: ``max(mtp + 1, parent.timestamp)``."""
    return max(median_time_past(timestamps) + 1, timestamps[-1])


def gen_difficulty() -> Dict[str, Any]:
    """Section 8.4 and rules 2 and 2a of section 8.2.

    Three kinds of vector: ``next`` (one history), ``chain`` (a chain replayed
    block by block) and ``timestamp`` (the lowest valid timestamp after a
    history, with accept/reject probes). Besides the generator's own cases it
    carries every proposal-A input of docs/research/difficulty-adjustment-vectors.json
    (computed by an independent implementation, ``diffsim/recommended.py``, with
    the floor 1). Each of those is first recomputed here with the floor 1 and
    must equal the research value, or generation fails; the vector then records
    the value under the floor of section 8.4.
    """
    vectors: List[Dict[str, Any]] = []
    research = json.loads(RESEARCH_VECTORS.read_text(encoding="utf-8"))

    def outcome(history: Sequence[Tuple[int, int]], initial: int, floor: Optional[int] = None) -> str:
        try:
            return ds(next_difficulty(list(history), initial, floor))
        except SpecError as exc:
            assert exc.code == "history-goes-back", exc.code
            return "invalid"

    def add(name: str, note: str, history: Sequence[Tuple[int, int]], initial: int) -> None:
        vectors.append(
            {
                "kind": "next",
                "name": name,
                "note": note,
                "initial": ds(initial),
                "floor": ds(difficulty_floor(initial)),
                "history_len": len(history),
                "history": [[ds(t), ds(d)] for t, d in history],
                "next": outcome(history, initial),
            }
        )

    def step(d: int, s: int, start: int = 1_800_000_000) -> List[Tuple[int, int]]:
        """A history of three entries whose parent has difficulty ``d`` and solve time ``s``."""
        return [(start - 60, 1), (start, 1), (start + s, d)]

    # The generator's own cases.
    for count in (0, 1, 2):
        add(f"short-history-{count}", "fewer than 3 entries (blocks 1 and 2): the initial difficulty", [(1_800_000_000 + 60 * i, 5000) for i in range(count)], 1234)
    add("block-3-reads-the-rule", "3 entries: the rule, not the initial difficulty", step(1_000_000, 60), 1234)
    for s in (0, 1, 30, 59, 60, 61, 120, 360, 3_600, 3_660, 86_400):
        add(f"solve-time-{s}", f"devnet-like floor (initial 1): D = 6,000,000,000, s = {s}", step(6_000_000_000, s), 1)
    add("network-floor-testnet", "initial 20,000,000 (at least 1,000,000): the floor is 1,000,000", step(1_000_000, 86_400), 20_000_000)
    add("network-floor-mainnet-placeholder", "initial 6,000,000,000: a day-long block from 1,200,000 stops at 1,000,000", step(1_200_000, 86_400), 6_000_000_000)
    add("network-floor-rises-again", "from the floor a fast block raises the difficulty (no trap)", step(1_000_000, 0), 20_000_000)
    add("network-floor-just-above", "a result just above the floor is not raised", step(1_017_000, 61), 20_000_000)
    add("devnet-floor", "devnet initial 200 (below 1,000,000): the floor is 1", step(2_000, 1_000_000), DEVNET_INITIAL_DIFFICULTY)
    add("devnet-floor-rises", "devnet: 200 after a solve time of 0 is 204", step(200, 0), DEVNET_INITIAL_DIFFICULTY)
    add("floor-boundary-below", "initial 999,999: the floor is 1", step(1_000_000, 86_400), 999_999)
    add("floor-boundary-at", "initial 1,000,000: the floor is 1,000,000", step(1_000_000, 86_400), 1_000_000)
    add("equal-timestamps", "parent and grandparent share a timestamp (s = 0, allowed by rule 2a)", step(5_900_000, 0), 1)
    add("parent-before-grandparent", "s < 0: not a valid chain (rule 2a); rejected, not wrapped", step(5_900_000, -1), 1)
    add("parent-at-zero-after-max", "s = -(2^64 - 1): rejected", [(0, 1), (2**64 - 1, 1), (0, 5)], 1)
    add("largest-solve-time", "s = 2^64 - 1: a 65-bit denominator", [(0, 1), (0, 1), (2**64 - 1, 2**128 - 1)], 1)
    add("saturation", "2^128 - 1 after s = 0 saturates at 2^128 - 1", step(2**128 - 1, 0), 1)
    add("only-last-two-read", "300 entries: only the last two are read", [(i, 2**128 - 1) for i in range(298)] + step(3_660_000, 120)[1:], 1)

    rng = DetRng("difficulty/random")
    for case in range(12):
        d = rng.randint(1, 2 ** rng.choice([20, 40, 64, 100, 127]))
        s = rng.choice([0, 1, 59, 60, 61, 300, 3_600, rng.randint(0, 10**6)])
        initial = rng.choice([1, DEVNET_INITIAL_DIFFICULTY, TESTNET_INITIAL_DIFFICULTY])
        add(f"random-{case}", "pseudo-random parent difficulty, solve time and initial difficulty (DetRng label difficulty/random)", step(d, s), initial)

    # A devnet-like chain from genesis, 30 s apart.
    chain: List[Tuple[int, int]] = [(GENESIS_TIME, DEVNET_INITIAL_DIFFICULTY)]
    for height in range(1, 8):
        add(
            f"chain-start-30s-block-{height}",
            f"difficulty of block {height} of a devnet-like chain (genesis time 1796342400, initial difficulty 200, "
            f"blocks 30 s apart): the history is the genesis block and the blocks before this one ({height} entries); "
            "block 3 is the first with a computed difficulty",
            chain,
            DEVNET_INITIAL_DIFFICULTY,
        )
        chain.append((GENESIS_TIME + 30 * height, next_difficulty(chain, DEVNET_INITIAL_DIFFICULTY)))

    # The research vectors (proposal A), cross-checked with the floor 1.
    ema = research["proposal_a_ema"]
    assert ema["N"] == 60
    for c in ema["cases"]:
        initial = int(c["initial"])
        history = [(int(t), int(d)) for t, d in c["history"]]
        if outcome(history, initial, 1) != c["expected"]:
            raise AssertionError(f"research case {c['name']!r}: {outcome(history, initial, 1)} != {c['expected']}")
        add("research: " + c["name"], "docs/research/difficulty-adjustment-vectors.json, proposal_a_ema", history, initial)
    for c in ema["chains"]:
        initial = int(c["initial"])
        for floor, want_difficulties, want_next in ((1, c["difficulties"], c["next"]), (None, None, None)):
            history = [(int(c["genesis_timestamp"]), initial)]
            for t in c["timestamps"]:
                history.append((int(t), next_difficulty(history, initial, floor)))
            got = [ds(d) for _, d in history[1:]]
            nxt = ds(next_difficulty(history, initial, floor))
            if floor == 1:
                if got != want_difficulties or nxt != want_next:
                    raise AssertionError(f"research chain {c['name']!r} differs")
        vectors.append(
            {
                "kind": "chain",
                "name": "research: " + c["name"],
                "note": "docs/research/difficulty-adjustment-vectors.json, proposal_a_ema.chains; 'difficulties' are those "
                "of blocks 1 .. n with the floor of section 8.4, 'next' that of block n + 1",
                "initial": ds(initial),
                "floor": ds(difficulty_floor(initial)),
                "genesis_timestamp": c["genesis_timestamp"],
                "timestamps": c["timestamps"],
                "difficulties": got,
                "next": nxt,
            }
        )
    for c in research["timestamp_rule"]["cases"]:
        timestamps = [int(t) for t in c["timestamps"]]
        lowest = lowest_valid_timestamp(timestamps)
        if ds(lowest) != c["min_valid"]:
            raise AssertionError(f"research timestamp case {c['name']!r}")
        checks = []
        for probe in c["checks"]:
            ok = int(probe["timestamp"]) >= lowest
            if ok != probe["valid"]:
                raise AssertionError(f"research timestamp case {c['name']!r}, probe {probe['timestamp']}")
            checks.append({"timestamp": probe["timestamp"], "valid": ok})
        vectors.append(
            {
                "kind": "timestamp",
                "name": "research: " + c["name"],
                "note": "rules 2 and 2a of section 8.2: a timestamp is valid (apart from the wall clock) iff it is at "
                "least max(mtp + 1, parent.timestamp); docs/research/difficulty-adjustment-vectors.json, timestamp_rule",
                "timestamps": c["timestamps"],
                "min_valid": ds(lowest),
                "checks": checks,
            }
        )

    return document(
        "Section 8.4: the difficulty, and rules 2 and 2a of section 8.2. Kind 'next': 'history' is [timestamp, "
        "difficulty] of recent blocks, oldest first, ending with the parent (the genesis block is an entry like any "
        "other); 'initial' is the network's initial difficulty; 'floor' = 1,000,000 if initial >= 1,000,000, else 1; 'next' is "
        "the difficulty of the following block, or 'invalid' when the parent's timestamp is below the grandparent's. "
        "Fewer than 3 entries: initial; otherwise ceil(D * 3600 / (3540 + s)) limited to [floor, 2^128 - 1], D the "
        "parent's difficulty, s the parent's timestamp minus the grandparent's. Kind 'chain': blocks 1 .. n with the "
        "given timestamps after a genesis block with 'genesis_timestamp' and difficulty 'initial'; 'difficulties' "
        "are theirs and 'next' that of block n + 1. Kind 'timestamp': 'min_valid' = max(mtp + 1, parent.timestamp) "
        "after 'timestamps' (mtp: upper median of the last min(11, len)), and the accept/reject decision for each "
        "probe. Vectors named 'research: ...' carry the proposal-A inputs of "
        "docs/research/difficulty-adjustment-vectors.json; with the floor 1 this generator reproduces every one of "
        "their values (checked at generation), and the values here are those under the floor of section 8.4."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-mmr.json
# ---------------------------------------------------------------------------


def gen_mmr() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    blocks = [(synth_hash(f"mmr/block/{i}"), 1000 + 17 * i) for i in range(10)]
    for n in range(0, 11):
        m = Mmr()
        for bh, diff in blocks[:n]:
            m.push_block(bh, diff)
        vectors.append(
            {
                "type": "root",
                "leaves": n,
                "blocks": [{"block_hash": hx(bh), "difficulty": ds(diff)} for bh, diff in blocks[:n]],
                "peaks": [hx(p.to_bytes()) for p in m.peaks()],
                "total_work": ds(sum(p.work for p in m.peaks())),
                "root": hx(m.root()),
            }
        )
    for n, index in ((1, 0), (7, 6), (10, 0), (10, 5), (10, 9)):
        m = Mmr()
        for bh, diff in blocks[:n]:
            m.push_block(bh, diff)
        proof = m.prove(index)
        node = mmr_leaf(*blocks[index])
        assert mmr_verify(m.root(), node, proof)
        vectors.append(
            {
                "type": "proof",
                "leaves": n,
                "leaf_index": index,
                "block_hash": hx(blocks[index][0]),
                "difficulty": ds(blocks[index][1]),
                "leaf_node": hx(node.to_bytes()),
                "siblings": [hx(s.to_bytes()) for s in proof.siblings],
                "peaks": [hx(p.to_bytes()) for p in proof.peaks],
                "peak_index": proof.peak_index,
                "root": hx(m.root()),
            }
        )
    big = Mmr()
    big.push_block(blocks[0][0], 2**128 - 1)
    big.push_block(blocks[1][0], 5)
    vectors.append(
        {
            "type": "root",
            "note": "work saturates at 2^128 - 1",
            "leaves": 2,
            "blocks": [
                {"block_hash": hx(blocks[0][0]), "difficulty": ds(2**128 - 1)},
                {"block_hash": hx(blocks[1][0]), "difficulty": ds(5)},
            ],
            "peaks": [hx(p.to_bytes()) for p in big.peaks()],
            "total_work": ds(big.peaks()[0].work),
            "root": hx(big.root()),
        }
    )
    return document(
        "Section 8.2 rule 5: header MMR, upstream construction with tags Qubiqoin/mmr/leaf|node|bag|root. "
        "leaf = (HP(leaf, block_hash, u128(difficulty)), work = difficulty); node = (HP(node, l.hash, r.hash, "
        "u128(work)), work = l.work + r.work, saturating); peaks are bagged right to left with HP(bag, p.hash, "
        "acc.hash, u128(work)); root = HP(root, hash, u128(work), u64(leaves)), with hash = 0^32 and work = 0 for "
        "the empty MMR. Nodes are serialized as hash || u128(work) (48 bytes). 'root' entries: leaf i is block i "
        "(the root with n leaves is the mmr_root of the header at height n). 'proof' entries follow the upstream "
        "proof layout: siblings from the leaf up to its peak, all peaks with the leaf's own peak replaced by a "
        "zero placeholder, and the index of that peak. Block hashes are synthetic (labels mmr/block/0..9)."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-filter.json
# ---------------------------------------------------------------------------


def gen_filter() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    prev = synth_hash("filter/prev")
    height = 4242
    key = filter_key(prev, height)
    for n in (0, 1, 2, 10, 100):
        elements = [synth_hash(f"filter/element/{n}/{i}") for i in range(n)]
        filt = build_filter(elements, prev, height)
        count, values = decode_filter(filt)
        assert count == n and values == filter_values(elements, prev, height)
        queries = []
        for e in elements[:3] + elements[-1:] if n > 3 else elements:
            assert filter_match(filt, prev, height, e)
            queries.append({"element": hx(e), "match": True})
        for i in range(4):
            e = synth_hash(f"filter/absent/{n}/{i}")
            queries.append({"element": hx(e), "match": filter_match(filt, prev, height, e)})
        assert not any(q["match"] for q in queries[-4:])
        vectors.append(
            {
                "type": "filter",
                "prev": hx(prev),
                "height": ds(height),
                "key": hx(key),
                "n": n,
                "f": ds(n * FILTER_M),
                "elements": [hx(e) for e in elements],
                "sorted_values": [ds(v) for v in values],
                "filter": hx(filt),
                "filter_hash": hx(filter_hash(filt)),
                "queries": queries,
            }
        )

    # Duplicates and input order do not matter; a different parent or height gives a different key.
    elements = [synth_hash(f"filter/element/10/{i}") for i in range(10)]
    shuffled = list(reversed(elements)) + elements[:4]
    filt = build_filter(shuffled, prev, height)
    assert filt == build_filter(elements, prev, height)
    vectors.append(
        {
            "type": "filter",
            "note": "the 10-element set given in reverse order with 4 duplicates: same filter as the n = 10 entry",
            "prev": hx(prev),
            "height": ds(height),
            "key": hx(key),
            "n": 10,
            "f": ds(10 * FILTER_M),
            "elements": [hx(e) for e in shuffled],
            "sorted_values": [ds(v) for v in filter_values(elements, prev, height)],
            "filter": hx(filt),
            "filter_hash": hx(filter_hash(filt)),
            "queries": [],
        }
    )
    other_prev = synth_hash("filter/other-prev")
    for p_hash, h_, note in ((other_prev, height, "same elements, different parent hash"), (prev, height + 1, "same elements, next height")):
        filt = build_filter(elements, p_hash, h_)
        vectors.append(
            {
                "type": "filter",
                "note": note,
                "prev": hx(p_hash),
                "height": ds(h_),
                "key": hx(filter_key(p_hash, h_)),
                "n": 10,
                "f": ds(10 * FILTER_M),
                "elements": [hx(e) for e in elements],
                "sorted_values": [ds(v) for v in filter_values(elements, p_hash, h_)],
                "filter": hx(filt),
                "filter_hash": hx(filter_hash(filt)),
                "queries": [{"element": hx(elements[0]), "match": True}],
            }
        )

    # The element set of a block (section 11) built from outputs.
    alice = single_owner_policy("alice").commitment()
    bob = single_owner_policy("bob").commitment()
    carol = single_owner_policy("carol").commitment()
    dave = single_owner_policy("dave").commitment()
    target = synth_hash("filter/target")
    salt = synth_hash("filter/salt")
    spent: List[TxOut] = [
        PayOut(10, alice),
        NameCommitOut(20, bob, commit_hash(b"alice", salt, bob, target, bob)),
        NameOut(30, carol, 1, b"old-name", synth_hash("filter/old-target")),
    ]
    created: List[TxOut] = [
        PayOut(5, bob),
        DataOut(b"data outputs are not filter elements"),
        NameCommitOut(6, alice, synth_hash("filter/some-commit")),
        NameOut(7, bob, 0, b"alice", target, salt),
        PayOut(8, bob),
    ]
    payout_owners = [dave, alice]
    elems = block_filter_elements(spent, created, payout_owners)
    filt = build_filter(elems, prev, height)
    vectors.append(
        {
            "type": "block_elements",
            "note": (
                "elements = commitments of spent outputs, commitments of created PAY / NAME_COMMIT / NAME outputs, "
                "payout owners, and for every created NAME output its target and H('Qubiqoin/qid/name/v1', name); "
                "duplicates removed. commit_hash, salt and the name/target of a spent NAME output are not elements."
            ),
            "prev": hx(prev),
            "height": ds(height),
            "key": hx(key),
            "spent_outputs": [hx(o.encode()) for o in spent],
            "created_outputs": [hx(o.encode()) for o in created],
            "payout_owners": [hx(o) for o in payout_owners],
            "elements": [hx(e) for e in elems],
            "n": len(elems),
            "filter": hx(filt),
            "filter_hash": hx(filter_hash(filt)),
        }
    )
    return document(
        "Section 11: compact block filter. key = first 16 bytes of HP('Qubiqoin/filter/key/v1', prev, u64(height)), "
        f"used as SipHash-2-4 key with k0 = LE64(key[0:8]) and k1 = LE64(key[8:16]); P = {FILTER_P}, M = {FILTER_M}, "
        "F = N * M; value = (SipHash-2-4(key, element) * F) >> 64; filter = u32(N) || Golomb-Rice(P) coding of "
        "the ascending differences of the sorted values (first difference is the first value), each coded as "
        "quotient in unary (1 bits then a 0 bit) followed by the P-bit remainder, bits written most significant "
        "first, final byte zero padded. 'sorted_values' are the hashed values before coding. 'queries' give "
        "membership results: present elements match; the listed absent elements do not match (a false positive "
        "is possible in principle with probability about 1/M per query, none occurs here). Elements are "
        "synthetic 32-byte values."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-genesis.json
# ---------------------------------------------------------------------------

# Genesis time and initial difficulty of devnet and testnet. These values were supplied by the
# specification author for the vectors; the specification text (sections 2 and 13) does not state
# them (SPEC-QUESTIONS.md Q28).
GENESIS_TIME = 1_796_342_400
DEVNET_INITIAL_DIFFICULTY = 200
TESTNET_INITIAL_DIFFICULTY = 20_000_000
# Made-up values for the mainnet-like example only. NOT the real mainnet genesis.
PLACEHOLDER_MAINNET_TIME = 1_800_000_000
PLACEHOLDER_MAINNET_DIFFICULTY = 1_000_000_000
MADE_UP_ANCHOR_HEIGHT = 900_000
MADE_UP_ANCHOR_HASH = "00000000000000000001" + "0123456789abcdef" * 2 + "fedcba987654"


def gen_genesis() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    assert len(MADE_UP_ANCHOR_HASH) == 64
    made_up = anchor_bytes(MADE_UP_ANCHOR_HEIGHT, MADE_UP_ANCHOR_HASH)
    cases = [
        (
            "devnet",
            "devnet genesis: initial difficulty 200, genesis time 1796342400, no anchor",
            DEVNET,
            GENESIS_TIME,
            DEVNET_INITIAL_DIFFICULTY,
            b"",
            None,
            False,
        ),
        (
            "testnet",
            "testnet genesis: initial difficulty 20000000, genesis time 1796342400, no anchor",
            TESTNET,
            GENESIS_TIME,
            TESTNET_INITIAL_DIFFICULTY,
            b"",
            None,
            False,
        ),
        (
            "mainnet-like-PLACEHOLDER-made-up-anchor",
            "PLACEHOLDER, NOT THE MAINNET GENESIS: mainnet parameters and message with a made-up Bitcoin anchor, "
            "a made-up initial difficulty and a made-up genesis time; it only exercises the anchored form",
            MAINNET,
            PLACEHOLDER_MAINNET_TIME,
            PLACEHOLDER_MAINNET_DIFFICULTY,
            made_up,
            (MADE_UP_ANCHOR_HEIGHT, MADE_UP_ANCHOR_HASH),
            True,
        ),
    ]
    for name, note, params, time_, difficulty, anchor, anchor_src, placeholder in cases:
        header = genesis_header(params, time_, difficulty, anchor)
        prev = genesis_prev(params, difficulty, anchor)
        labelled = labelled_genesis_parts(params, difficulty, anchor)
        assert header.prev == prev and len(labelled) == 38
        block_hash_ = header.block_hash()
        vectors.append(
            {
                "name": name,
                "note": note,
                "placeholder": placeholder,
                "network": params.name,
                "chain_id": params.chain_id,
                "network_id": params.network_id,
                "pow_parameters": params.pow_params,
                "message": hx(genesis_message(params)),
                "message_text": params.genesis_message,
                "anchor": hx(anchor),
                "anchor_bitcoin_height": ds(anchor_src[0]) if anchor_src else None,
                "anchor_bitcoin_block_hash_hex": anchor_src[1] if anchor_src else None,
                "initial_difficulty": ds(difficulty),
                "genesis_time": ds(time_),
                "params": {
                    "maturity": ds(params.maturity),
                    "payout_interval": ds(params.payout_interval),
                    "qid_open_height": ds(params.qid_open_height),
                    "commit_min": ds(params.commit_min),
                    "commit_max": ds(params.commit_max),
                    "period": ds(params.period),
                    "grace": ds(params.grace),
                },
                "part_labels": [label for label, _ in labelled],
                "parts": [hx(part) for _, part in labelled],
                "genesis_prev": hx(prev),
                "genesis_header_fields": header_json(header),
                "genesis_header": hx(header.encode()),
                "genesis_block_hash": hx(block_hash_),
                "chain_seed": hx(block_hash_),
                "domain": hx(domain(params.chain_id, block_hash_)),
            }
        )
    return document(
        "Section 13: genesis. genesis_prev = HP('Qubiqoin/genesis/v1', parts...) with the 38 parts listed in "
        "'parts' in order ('part_labels' names each one). 'genesis_header' is the full 300-byte genesis header "
        "(version 1, height 0, prev = genesis_prev, mmr_root of the empty MMR, tx_root and witness_root of no "
        "leaves, share_root of no shares, filter_hash of the filter u32(0), payout_digest of no payouts, miner "
        "0^32, nonce 0, the genesis time and the initial difficulty); 'genesis_block_hash' is its block hash, "
        "which is also chain_seed (section 8.3); 'domain' = HP('Qubiqoin/domain/v1', chain_id, genesis_block_hash). "
        "The genesis messages are those of section 2. The initial difficulty and genesis time of the 'devnet' "
        "and 'testnet' entries were given by the specification author for these vectors; the specification "
        "text itself does not state them yet (tools/refimpl/SPEC-QUESTIONS.md, Q28), so these two entries are "
        "final only if those values are. The third entry is a PLACEHOLDER ('placeholder': true): its anchor, "
        "initial difficulty and genesis time are made up and it is NOT the mainnet genesis."
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# ref-chain.json
# ---------------------------------------------------------------------------

CHAIN_BLOCKS = 12
CHAIN_SPACING = 60


def gen_chain() -> Dict[str, Any]:
    vectors: List[Dict[str, Any]] = []
    params = DEVNET
    miners = [
        ("alice", single_owner_policy("alice").commitment()),
        ("bob", single_owner_policy("bob").commitment()),
    ]
    state = genesis_state(params, GENESIS_TIME, DEVNET_INITIAL_DIFFICULTY)
    genesis = state.tip

    def accounts_json(st: ChainState) -> List[Dict[str, Any]]:
        return [
            {"owner": hx(o), "amount": ds(acct.amount), "since": ds(acct.since)}
            for o, acct in sorted(st.rewards.accounts.items())
        ]

    def utxo_json(st: ChainState) -> List[Dict[str, Any]]:
        return [
            {
                "txid": hx(op[0]),
                "index": op[1],
                "output": hx(entry.output.encode()),
                "value": ds(entry.output.value),
                "created_height": ds(entry.height),
                "is_reward": entry.is_reward,
                "spendable_from_height": ds(entry.height + params.maturity) if entry.is_reward else ds(entry.height),
            }
            for op, entry in sorted(st.utxo.items())
        ]

    vectors.append(
        {
            "type": "genesis",
            "network": params.name,
            "chain_id": params.chain_id,
            "genesis_time": ds(GENESIS_TIME),
            "initial_difficulty": ds(DEVNET_INITIAL_DIFFICULTY),
            "maturity": ds(params.maturity),
            "payout_interval": ds(params.payout_interval),
            "block_spacing_seconds": CHAIN_SPACING,
            "miners": [{"label": label, "commitment": hx(c), "note": "commitment of the single-owner policy of synthetic bundle " + label} for label, c in miners],
            "height": ds(0),
            "header": hx(genesis.encode()),
            "block": hx(Block(genesis, (), ()).encode()),
            "block_hash": hx(genesis.block_hash()),
            "domain": hx(state.domain()),
            "next_mmr_root": hx(state.mmr_root()),
            "pool_after": ds(0),
            "accounts_after": [],
            "utxo_after": [],
            "issued": ds(0),
        }
    )

    for h in range(1, CHAIN_BLOCKS + 1):
        label, miner = miners[(h - 1) % 2]
        history = state.history()
        block, fx = build_block(state, GENESIS_TIME + CHAIN_SPACING * h, miner, nonce=0)
        new_state, fx_check = connect_block(state, block)
        assert fx == fx_check
        header = block.header
        credited = fx.reward_effects.credited
        utxo_sum = sum(e.output.value for e in new_state.utxo.values())
        assert new_state.rewards.pool + new_state.rewards.total_accounts() + utxo_sum == issued_through(h)
        vectors.append(
            {
                "type": "block",
                "height": ds(h),
                "timestamp": ds(header.timestamp),
                "miner_label": label,
                "miner": hx(miner),
                "history_len": len(history),
                "parent_mtp": ds(fx.mtp),
                "difficulty": ds(header.difficulty),
                "header_fields": header_json(header),
                "header": hx(header.encode()),
                "block": hx(block.encode()),
                "pow_hash": hx(header.pow_hash()),
                "block_hash": hx(header.block_hash()),
                "next_mmr_root": hx(new_state.mmr_root()),
                "subsidy": ds(subsidy(h)),
                "fees": ds(0),
                "pool_before_credits": ds(state.rewards.pool + fx.subsidy_and_fees),
                "credits": [{"owner": hx(o), "weight": ds(w)} for o, w in fx.credits],
                "credited": ds(credited),
                "payouts": [
                    {
                        "index": j,
                        "owner": hx(p.owner),
                        "value": ds(p.value),
                        "outpoint_txid": hx(op[0]),
                        "outpoint_index": op[1],
                        "output": hx(PayOut(p.value, p.owner).encode()),
                        "is_reward": True,
                        "created_height": ds(h),
                        "spendable_from_height": ds(h + params.maturity),
                    }
                    for j, (p, op) in enumerate(zip(fx.payouts, fx.payout_outpoints))
                ],
                "payout_digest": hx(fx.payout_digest),
                "filter_key": hx(filter_key(fx.parent_hash, h)),
                "filter_elements": [hx(e) for e in fx.filter_elements],
                "filter": hx(fx.filter),
                "filter_hash": hx(fx.filter_hash),
                "pool_after": ds(new_state.rewards.pool),
                "accounts_after": accounts_json(new_state),
                "utxo_after": utxo_json(new_state),
                "utxo_total": ds(utxo_sum),
                "issued": ds(issued_through(h)),
                "supply_invariant": "issued == pool_after + sum(accounts_after.amount) + utxo_total",
            }
        )
        state = new_state

    return document(
        "A small synthetic devnet chain: the genesis block and 12 empty blocks, for checking header chaining "
        "(8.2 rule 1), the header MMR (8.2.1), the difficulty (8.4), rewards and payouts (10, 10.1, devnet "
        "payout interval 4), the compact filter (11) and the supply invariant (10.2) step by step. NO PROOF OF "
        "WORK: every nonce is 0 and no KryptoHash was computed, so these headers do NOT satisfy rule 6 of 8.2 "
        "and would be rejected by a node; skip that rule (and the wall-clock rule 3) when replaying. NO REAL "
        "SIGNATURES and NO TRANSACTIONS: every block has an empty body (n_shares = 0, n_txs = 0), so tx_root "
        "and witness_root are the empty roots and share_root is the root of no shares. Built purely with "
        "tools/refimpl. Timestamps are genesis_time + 60 * height; difficulty is next_difficulty(history) with "
        "the whole chain so far as history (the initial difficulty for blocks 1 and 2, the rule from block 3, "
        "which keeps the initial difficulty because the spacing equals the target). Miners alternate: "
        "alice mines odd heights, bob even heights; their commitments are single-owner policy commitments of "
        "synthetic key bundles. The only credited share of a block is its own header with weight = difficulty. "
        "Per block: 'header' is the 300-byte header, 'block' the full block encoding (header || u32(0) || "
        "u32(0)), 'next_mmr_root' the mmr_root the NEXT header must carry (the MMR over blocks 0..height), "
        "'pool_before_credits' = previous pool + subsidy + fees, 'credited' the total credited by the block, "
        "'payouts' the block's payouts in order with their reward outpoints (HP('Qubiqoin/payout/v1', parent "
        "hash, u64(height)), index) and PAY outputs, 'filter_elements' the sorted distinct filter elements "
        "(here just the payout owners), 'pool_after' / 'accounts_after' / 'utxo_after' the reward pool, all "
        "accounts and all unspent outputs after the block, and 'issued' = issued(height). The genesis time and "
        "initial difficulty were given by the specification author (see ref-genesis.json)."
        + SYNTHETIC_NOTE
        + CONVENTIONS,
        vectors,
    )


# ---------------------------------------------------------------------------
# Driver
# ---------------------------------------------------------------------------

GENERATORS: List[Tuple[str, Callable[[], Dict[str, Any]]]] = [
    ("ref-hashes.json", gen_hashes),
    ("ref-keybundle.json", gen_keybundle),
    ("ref-policy.json", gen_policy),
    ("ref-tx.json", gen_tx),
    ("ref-sighash.json", gen_sighash),
    ("ref-address.json", gen_address),
    ("ref-header.json", gen_header),
    ("ref-block.json", gen_block),
    ("ref-merkle.json", gen_merkle),
    ("ref-names.json", gen_names),
    ("ref-rewards.json", gen_rewards),
    ("ref-difficulty.json", gen_difficulty),
    ("ref-mmr.json", gen_mmr),
    ("ref-filter.json", gen_filter),
    ("ref-genesis.json", gen_genesis),
    ("ref-chain.json", gen_chain),
]


def render(doc: Dict[str, Any]) -> bytes:
    """Serialize one document: UTF-8 (ASCII only), two-space indent, LF line endings, final newline."""
    text = json.dumps(doc, indent=2, ensure_ascii=True, sort_keys=False)
    return (text + "\n").encode("ascii")


def normalize_newlines(data: bytes) -> bytes:
    """Undo CRLF conversion of a checkout. The generator itself never emits a carriage return."""
    return data.replace(b"\r\n", b"\n")


def build_all() -> Dict[str, bytes]:
    """Generate every vector file in memory: file name -> exact file bytes."""
    return {name: render(fn()) for name, fn in GENERATORS}


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT, help="output directory (default: docs/spec/vectors)")
    parser.add_argument("--check", action="store_true", help="do not write; fail if the files on disk differ")
    args = parser.parse_args(argv)

    files = build_all()
    status = 0
    if not args.check:
        args.out.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        path = args.out / name
        count = len(json.loads(data)["vectors"])
        digest = hashlib.sha256(data).hexdigest()
        if args.check:
            on_disk = path.read_bytes() if path.exists() else None
            if on_disk == data:
                verdict = "ok      "
            elif on_disk is not None and normalize_newlines(on_disk) == data:
                # A git checkout with CRLF conversion; the content is the same.
                verdict = "ok(crlf)"
            else:
                verdict = "DIFFERS "
                status = 1
            print(f"{verdict}{name}: {count} vectors, {len(data)} bytes, sha256 {digest}")
        else:
            path.write_bytes(data)
            print(f"wrote {name}: {count} vectors, {len(data)} bytes, sha256 {digest}")
    return status


if __name__ == "__main__":
    raise SystemExit(main())
