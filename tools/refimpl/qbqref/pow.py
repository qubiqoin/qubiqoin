"""The parts of section 8.3 that are stated in the specification text.

    epoch      = height / 16,384                      (integer division)
    epoch_seed = HP("KryptoHash/v1/epoch-seed", chain_seed, u64(epoch))
    chain_seed = block_hash(genesis)

A KryptoHash output is valid for difficulty ``d`` iff ``hash * d < 2^256``,
the 32 hash bytes read as a little-endian 256-bit integer.

KryptoHash itself (cache, dataset, mixing) is NOT implemented here: the
specification defines it by the upstream code and by
``docs/spec/vectors/kryptohash.json``. These helpers only cover the epoch
arithmetic, the epoch seed and the target comparison on a given 32-byte
output.
"""

from __future__ import annotations

from .codec import U64_MAX, U128_MAX, u64
from .errors import SpecError
from .hashes import HP
from .params import EPOCH_LENGTH, SHARE_RATIO

TAG_EPOCH_SEED = "KryptoHash/v1/epoch-seed"


def epoch(height: int) -> int:
    """Section 8.3: ``epoch = height / 16,384`` (integer division)."""
    if not 0 <= height <= U64_MAX:
        raise SpecError("int-out-of-range", "height")
    return height // EPOCH_LENGTH


def epoch_seed(chain_seed: bytes, epoch_number: int) -> bytes:
    """Section 8.3: ``HP("KryptoHash/v1/epoch-seed", chain_seed, u64(epoch))``.

    ``chain_seed`` is ``block_hash(genesis)``.
    """
    if len(chain_seed) != 32:
        raise SpecError("bad-field", "chain_seed must be 32 bytes")
    return HP(TAG_EPOCH_SEED, bytes(chain_seed), u64(epoch_number))


def hash_as_integer(kryptohash_output: bytes) -> int:
    """Section 8.3: the 32 output bytes read as a little-endian 256-bit integer."""
    if len(kryptohash_output) != 32:
        raise SpecError("bad-field", "KryptoHash output must be 32 bytes")
    return int.from_bytes(kryptohash_output, "little")


def meets_difficulty(kryptohash_output: bytes, difficulty: int) -> bool:
    """Section 8.3: valid for difficulty ``d`` iff ``hash * d < 2^256``."""
    if not 0 <= difficulty <= U128_MAX:
        raise SpecError("int-out-of-range", "difficulty must be u128")
    return hash_as_integer(kryptohash_output) * difficulty < (1 << 256)


def max_difficulty(kryptohash_output: bytes) -> int:
    """The largest ``u128`` difficulty a KryptoHash output meets."""
    value = hash_as_integer(kryptohash_output)
    if value == 0:
        return U128_MAX
    return min(U128_MAX, ((1 << 256) - 1) // value)


def share_target_difficulty(share_difficulty: int) -> int:
    """Section 8.6: a share is verified against ``max(1, s.difficulty / 32)``."""
    return max(1, share_difficulty // SHARE_RATIO)
