"""Genesis (section 13).

``genesis.prev`` commits to the consensus parameters as 38 length-prefixed
parts, in this order:

    genesis.prev = HP("Qubiqoin/genesis/v1",
        chain_id, message, anchor,
        u8(network id), pow_parameters, u128(initial_difficulty),
        u64(500,000,000), u64(2,100,000), u64(MAX_SUPPLY),
        u64(maturity), u64(payout_interval),
        u128(32), u64(32), u128(8), u128(4),
        u64(256), u64(64), u64(60), u64(60), u128(1,000,000), u64(11), u64(300),
        u64(4,194,304), u64(1,048,576), u64(8), u64(16), u64(80),
        u64(QID_OPEN_HEIGHT), u64(COMMIT_MIN), u64(COMMIT_MAX), u64(PERIOD), u64(GRACE),
        u64(3), u64(32),
        u64(5,000,000,000), u64(1,000,000,000), u64(100,000,000),
        "KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1|EMA-60|Shares-v1|QID-v1|Filter-v1")

Written from the specification text only. The genesis message of each network
is in section 2 (``NetworkParams.genesis_message``). The initial difficulty,
the genesis time and the anchor are set when genesis is frozen and are
arguments here.
"""

from __future__ import annotations

from typing import List, Optional, Tuple

from .codec import u8, u32, u64, u128
from .errors import SpecError
from .hashes import HP
from .header import HEADER_VERSION, Header
from .merkle import filter_hash, payout_digest, share_root, tx_root, witness_root
from .mmr import empty_root
from .params import (
    EMA_N,
    HALVING_INTERVAL,
    INITIAL_SUBSIDY,
    MAX_BLOCK_BYTES,
    MAX_BRANCHES,
    MAX_DATA_BYTES,
    MAX_FUTURE_DRIFT,
    MAX_KEYS_PER_BRANCH,
    MAX_PAYOUTS_PER_BLOCK,
    MAX_SHARE_WEIGHT,
    MAX_SHARES_PER_BLOCK,
    MAX_SUPPLY,
    MAX_TX_BYTES,
    MIN_INITIAL_DIFFICULTY,
    MTP_WINDOW,
    NAME_FEE_LEN3,
    NAME_FEE_LEN4,
    NAME_FEE_LEN5_PLUS,
    NAME_MAX_LEN,
    NAME_MIN_LEN,
    POOL_SPREAD,
    SHARE_RATIO,
    SHARE_WINDOW,
    TARGET_SPACING,
    NetworkParams,
)

TAG_GENESIS = "Qubiqoin/genesis/v1"
PROTOCOL_STRING = (
    "KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1"
    "|EMA-60|Shares-v1|QID-v1|Filter-v1"
)
GENESIS_PART_COUNT = 38

_HEX = frozenset("0123456789abcdef")


def anchor_bytes(bitcoin_height: int, bitcoin_block_hash_hex: str) -> bytes:
    """Section 13: ``u64(bitcoin_height)`` followed by the Bitcoin block hash as 64
    lower-case hexadecimal ASCII characters in the usual display order."""
    if len(bitcoin_block_hash_hex) != 64 or any(c not in _HEX for c in bitcoin_block_hash_hex):
        raise SpecError("bad-field", "bitcoin block hash must be 64 lower-case hex characters")
    return u64(bitcoin_height) + bitcoin_block_hash_hex.encode("ascii")


def genesis_message(params: NetworkParams) -> bytes:
    """Section 2: the network's genesis message as UTF-8 bytes."""
    return params.genesis_message.encode("utf-8")


def labelled_genesis_parts(
    params: NetworkParams,
    initial_difficulty: int,
    anchor: bytes = b"",
    message: Optional[bytes] = None,
) -> List[Tuple[str, bytes]]:
    """The 38 parts of ``genesis.prev`` in order, each with the label the specification gives it.

    ``message`` defaults to the network's genesis message of section 2;
    ``anchor`` is ``anchor_bytes(...)`` or empty on networks without one.
    """
    msg = genesis_message(params) if message is None else bytes(message)
    parts: List[Tuple[str, bytes]] = [
        ("chain_id", params.chain_id.encode("ascii")),
        ("message", msg),
        ("anchor", bytes(anchor)),
        ("u8(network id)", u8(params.network_id)),
        ("pow_parameters", params.pow_params.encode("ascii")),
        ("u128(initial_difficulty)", u128(initial_difficulty)),
        ("u64 initial subsidy", u64(INITIAL_SUBSIDY)),
        ("u64 halving interval", u64(HALVING_INTERVAL)),
        ("u64 MAX_SUPPLY", u64(MAX_SUPPLY)),
        ("u64 maturity", u64(params.maturity)),
        ("u64 payout_interval", u64(params.payout_interval)),
        ("u128 share ratio", u128(SHARE_RATIO)),
        ("u64 share window", u64(SHARE_WINDOW)),
        ("u128 pool spread", u128(POOL_SPREAD)),
        ("u128 maximum share weight", u128(MAX_SHARE_WEIGHT)),
        ("u64 shares per block", u64(MAX_SHARES_PER_BLOCK)),
        ("u64 payouts per block", u64(MAX_PAYOUTS_PER_BLOCK)),
        ("u64 target spacing", u64(TARGET_SPACING)),
        ("u64 averaging constant N", u64(EMA_N)),
        ("u128 minimum difficulty bound", u128(MIN_INITIAL_DIFFICULTY)),
        ("u64 median-time window", u64(MTP_WINDOW)),
        ("u64 maximum future drift", u64(MAX_FUTURE_DRIFT)),
        ("u64 block bytes", u64(MAX_BLOCK_BYTES)),
        ("u64 transaction bytes", u64(MAX_TX_BYTES)),
        ("u64 branches per policy", u64(MAX_BRANCHES)),
        ("u64 keys per branch", u64(MAX_KEYS_PER_BRANCH)),
        ("u64 DATA payload bytes", u64(MAX_DATA_BYTES)),
        ("u64 QID_OPEN_HEIGHT", u64(params.qid_open_height)),
        ("u64 COMMIT_MIN", u64(params.commit_min)),
        ("u64 COMMIT_MAX", u64(params.commit_max)),
        ("u64 PERIOD", u64(params.period)),
        ("u64 GRACE", u64(params.grace)),
        ("u64 minimum name length", u64(NAME_MIN_LEN)),
        ("u64 maximum name length", u64(NAME_MAX_LEN)),
        ("u64 name fee, length 3", u64(NAME_FEE_LEN3)),
        ("u64 name fee, length 4", u64(NAME_FEE_LEN4)),
        ("u64 name fee, length 5 and more", u64(NAME_FEE_LEN5_PLUS)),
        ("protocol string", PROTOCOL_STRING.encode("ascii")),
    ]
    assert len(parts) == GENESIS_PART_COUNT
    return parts


def genesis_parts(
    params: NetworkParams,
    initial_difficulty: int,
    anchor: bytes = b"",
    message: Optional[bytes] = None,
) -> List[bytes]:
    """The 38 ordered parts hashed into ``genesis.prev`` (section 13)."""
    return [part for _, part in labelled_genesis_parts(params, initial_difficulty, anchor, message)]


def genesis_prev(
    params: NetworkParams,
    initial_difficulty: int,
    anchor: bytes = b"",
    message: Optional[bytes] = None,
) -> bytes:
    """Section 13: the ``prev`` field of the genesis header."""
    return HP(TAG_GENESIS, *genesis_parts(params, initial_difficulty, anchor, message))


def genesis_header(
    params: NetworkParams,
    genesis_time: int,
    initial_difficulty: int,
    anchor: bytes = b"",
    message: Optional[bytes] = None,
) -> Header:
    """Section 13: the genesis header.

    ``version = 1``, ``height = 0``, ``prev = genesis.prev``, ``mmr_root`` of
    the empty MMR, ``tx_root`` and ``witness_root`` of no leaves, ``share_root``
    of no shares, ``filter_hash`` of the filter ``u32(0)``, ``payout_digest`` of
    no payouts, ``miner = 0^32``, ``nonce = 0``, the network's genesis time and
    initial difficulty.
    """
    empty_filter = u32(0)  # section 11: with N = 0 the filter is u32(0)
    return Header(
        version=HEADER_VERSION,
        height=0,
        prev=genesis_prev(params, initial_difficulty, anchor, message),
        mmr_root=empty_root(),
        tx_root=tx_root([]),
        witness_root=witness_root([]),
        share_root=share_root([]),
        filter_hash=filter_hash(empty_filter),
        payout_digest=payout_digest([]),
        miner=bytes(32),
        timestamp=genesis_time,
        difficulty=initial_difficulty,
        nonce=0,
    )
