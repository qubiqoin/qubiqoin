"""Units, limits and per-network parameters (sections 1.2, 2 and 14)."""

from __future__ import annotations

from dataclasses import dataclass

# Section 1.2
COIN = 100_000_000  # 1 QBQ in qubit
MAX_SUPPLY = 2_100_000_000_000_000

# Section 14 (limits summary) and section 5
MAX_BLOCK_BYTES = 4_194_304
MAX_TX_BYTES = 1_048_576
MAX_POLICY_BYTES = 4_538
MAX_BRANCHES = 8
MAX_KEYS_PER_BRANCH = 16
MAX_SHARES_PER_BLOCK = 256
MAX_PAYOUTS_PER_BLOCK = 64
MAX_DATA_BYTES = 80
NAME_MIN_LEN = 3
NAME_MAX_LEN = 32

# Sections 8.6 and 10 (also committed by section 13)
SHARE_RATIO = 32
SHARE_WINDOW = 4
POOL_SPREAD = 8
MAX_SHARE_WEIGHT = 4

# Section 2: the least initial difficulty of every network except devnet.
# Section 8.4 bounds its floor by it; section 13 commits to it.
MIN_INITIAL_DIFFICULTY = 1_000_000

# Section 10 / 13
INITIAL_SUBSIDY = 500_000_000
HALVING_INTERVAL = 2_100_000

# Sections 8.2, 8.3, 8.4 (also committed by section 13)
TARGET_SPACING = 60
EMA_N = 60  # the averaging constant N of section 8.4
MTP_WINDOW = 11
MAX_FUTURE_DRIFT = 300
EPOCH_LENGTH = 16_384

# Section 9.4 / 13: name fees for lengths 3, 4 and 5+
NAME_FEE_LEN3 = 50 * COIN
NAME_FEE_LEN4 = 10 * COIN
NAME_FEE_LEN5_PLUS = 1 * COIN


@dataclass(frozen=True)
class NetworkParams:
    """One column of the table in section 2, plus the network's genesis message (section 2).

    Initial difficulty, genesis time and the Bitcoin anchor are not in the
    table: the specification sets them when genesis is frozen, so they are
    arguments wherever they are needed.
    """

    name: str
    chain_id: str
    magic: bytes
    network_id: int
    p2p_port: int
    api_port: int
    hrp: str
    maturity: int
    payout_interval: int
    pow_params: str
    qid_open_height: int
    commit_min: int
    commit_max: int
    period: int
    grace: int
    genesis_message: str


MAINNET = NetworkParams(
    name="mainnet",
    chain_id="qubiqoin-mainnet-1",
    magic=b"QBQ1",
    network_id=1,
    p2p_port=40333,
    api_port=40334,
    hrp="qbq",
    maturity=100,
    payout_interval=360,
    pow_params="STANDARD",
    qid_open_height=1_440,
    commit_min=6,
    commit_max=4_320,
    period=525_600,
    grace=43_200,
    genesis_message="QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend.",
)

TESTNET = NetworkParams(
    name="testnet",
    chain_id="qubiqoin-testnet-1",
    magic=b"QBT1",
    network_id=2,
    p2p_port=41333,
    api_port=41334,
    hrp="tqbq",
    maturity=20,
    payout_interval=360,
    pow_params="STANDARD",
    qid_open_height=20,
    commit_min=2,
    commit_max=4_320,
    period=2_000,
    grace=200,
    genesis_message="QUBIQOIN testnet",
)

DEVNET = NetworkParams(
    name="devnet",
    chain_id="qubiqoin-devnet-1",
    magic=b"QBD1",
    network_id=3,
    p2p_port=42333,
    api_port=42334,
    hrp="dqbq",
    maturity=2,
    payout_interval=4,
    pow_params="DEVNET",
    qid_open_height=5,
    commit_min=2,
    commit_max=4_320,
    period=60,
    grace=20,
    genesis_message="QUBIQOIN devnet",
)

NETWORKS = {p.name: p for p in (MAINNET, TESTNET, DEVNET)}


def min_initial_difficulty(params: NetworkParams) -> int:
    """Section 2: 1 on devnet, ``MIN_INITIAL_DIFFICULTY`` on every other network."""
    return 1 if params.network_id == DEVNET.network_id else MIN_INITIAL_DIFFICULTY


def initial_difficulty_is_valid(params: NetworkParams, initial_difficulty: int) -> bool:
    """Section 2: whether ``initial_difficulty`` makes ``params`` a network the rules allow.

    A parameter set below the minimum is not a QUBIQOIN network and no header
    is valid under it.
    """
    return initial_difficulty >= min_initial_difficulty(params)
