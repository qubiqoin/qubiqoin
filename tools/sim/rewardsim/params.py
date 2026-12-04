"""Consensus constants of the share reward scheme.

Values are copied from upstream `crates/krypton-core/src/params.rs` (lines 254-266),
`emission.rs` (lines 5-8) and `difficulty.rs` (lines 4-6). QUBIQOIN keeps all of
them (docs/spec/consensus-v1.md sections 8.4, 8.6, 10 and 14).
"""

U64_MAX = (1 << 64) - 1
U128_MAX = (1 << 128) - 1

# params.rs
SHARE_RATIO = 32            # a share needs 1/32 of the block work
SHARE_WINDOW = 32           # includable while share.height + 32 > block.height
MAX_SHARES_PER_BLOCK = 256  # shares in a block body (the block's own header is extra)
POOL_SPREAD = 8             # credit = pool * weight / (8 * 32 * difficulty)
MAX_SHARE_WEIGHT = 4        # weight is capped at 4 block difficulties
MAX_PAYOUTS_PER_BLOCK = 64
MEDIAN_TIME_WINDOW = 11
MAX_FUTURE_DRIFT = 300

# emission.rs / consensus-v1.md section 10 (identical numbers)
INITIAL_SUBSIDY = 500_000_000
HALVING_INTERVAL = 2_100_000

# difficulty.rs
TARGET_SPACING = 60
LWMA_WINDOW = 90
MIN_DIFFICULTY = 1

# network parameter (mainnet and testnet: 360; devnet: 4)
PAYOUT_INTERVAL = 360


def subsidy(height: int) -> int:
    """Block subsidy at `height` (emission.rs:11-21)."""
    if height == 0:
        return 0
    halvings = (height - 1) // HALVING_INTERVAL
    if halvings >= 64:
        return 0
    return INITIAL_SUBSIDY >> halvings
