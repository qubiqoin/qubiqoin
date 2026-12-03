"""Rewards and supply (section 10).

INDEPENDENCE NOTE: section 10 says "exactly as upstream (reward::apply,
mul_div bit for bit)". The integer behaviour of ``subsidy``,
``issued_through``, ``mul_div`` and ``apply_rewards`` was taken from the
upstream source (krypton-core ``emission.rs`` and ``reward.rs``), read-only.
The payout outpoint (section 10.1) is implemented from the specification text
only.

    subsidy(0) = 0
    subsidy(h) = 0                                     if (h - 1) / 2,100,000 >= 64
               = 500,000,000 >> ((h - 1) / 2,100,000)  otherwise
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

from .codec import U64_MAX, U128_MAX, u64
from .errors import SpecError, ValidationError
from .hashes import HP
from .params import (
    HALVING_INTERVAL,
    INITIAL_SUBSIDY,
    MAX_PAYOUTS_PER_BLOCK,
    MAX_SHARE_WEIGHT,
    POOL_SPREAD,
    SHARE_RATIO,
)

TAG_PAYOUT = "Qubiqoin/payout/v1"


def subsidy(height: int) -> int:
    """Section 10: block subsidy at ``height`` (height 0 is genesis and issues nothing)."""
    if height < 0 or height > U64_MAX:
        raise SpecError("int-out-of-range", "height")
    if height == 0:
        return 0
    halvings = (height - 1) // HALVING_INTERVAL
    if halvings >= 64:
        return 0
    return INITIAL_SUBSIDY >> halvings


def issued_through(height: int) -> int:
    """Section 10.2: ``issued(h)`` = sum of ``subsidy(1..h)``, in closed form."""
    if height < 0 or height > U64_MAX:
        raise SpecError("int-out-of-range", "height")
    total = 0
    remaining = height
    epoch = 0
    while remaining > 0 and epoch < 64:
        n = min(remaining, HALVING_INTERVAL)
        total += n * (INITIAL_SUBSIDY >> epoch)
        remaining -= n
        epoch += 1
    return total


def last_subsidy_height() -> int:
    """The last height with a non-zero subsidy (section 10: 60,900,000)."""
    epoch = 0
    while INITIAL_SUBSIDY >> epoch > 0:
        epoch += 1
    return epoch * HALVING_INTERVAL


def mul_div(a: int, b: int, c: int) -> int:
    """Section 10: ``mul_div(a: u64, b: u128, c: u128)``.

    Return 0 if ``c == 0``; while ``b >= 2^63`` or ``c >= 2^63`` shift both
    right by one; return 0 if ``c == 0``; return ``a * b / c`` in 128-bit
    arithmetic. With ``a < 2^64`` and ``b < 2^63`` the product is below 2^127,
    so the 128-bit product never overflows.
    """
    if not 0 <= a <= U64_MAX:
        raise SpecError("int-out-of-range", "mul_div a must be u64")
    if not 0 <= b <= U128_MAX or not 0 <= c <= U128_MAX:
        raise SpecError("int-out-of-range", "mul_div b and c must be u128")
    if c == 0:
        return 0
    while b >= (1 << 63) or c >= (1 << 63):
        b >>= 1
        c >>= 1
    if c == 0:
        return 0
    return (a * b) // c


def _sat_mul_u128(a: int, b: int) -> int:
    """u128 saturating multiplication, as upstream ``saturating_mul``."""
    return min(a * b, U128_MAX)


def share_difficulty(block_difficulty: int) -> int:
    """Section 8.6: a share must meet ``max(1, difficulty / 32)``."""
    return max(1, block_difficulty // SHARE_RATIO)


@dataclass(frozen=True)
class Account:
    """Unpaid credit of one miner commitment. ``since`` is the height of its first credit since its last payout."""

    amount: int
    since: int


@dataclass(frozen=True)
class Payout:
    """A reward payout: ``owner`` commitment and ``value`` in qubit."""

    owner: bytes
    value: int


@dataclass
class RewardState:
    """The consensus reward state: pool balance and accounts by owner commitment."""

    pool: int = 0
    accounts: Dict[bytes, Account] = field(default_factory=dict)

    def due_accounts(self, max_since: int, limit: int) -> List[Tuple[bytes, Account]]:
        """Accounts with ``since <= max_since``, ordered by ``(since, owner)``, at most ``limit``."""
        due = [(o, a) for o, a in self.accounts.items() if a.since <= max_since]
        due.sort(key=lambda item: (item[1].since, item[0]))
        return due[:limit]

    def total_accounts(self) -> int:
        """Sum of all account balances."""
        return sum(a.amount for a in self.accounts.values())


@dataclass(frozen=True)
class RewardEffects:
    """Result of applying one block's rewards.

    ``accounts`` lists the new state of every account the block touched,
    ordered by owner; ``None`` means removed after payout.
    """

    pool: int
    accounts: Tuple[Tuple[bytes, Optional[Account]], ...]
    payouts: Tuple[Payout, ...]
    credited: int


def apply_rewards(
    state: RewardState,
    height: int,
    difficulty: int,
    inflow: int,
    shares: Sequence[Tuple[bytes, int]],
    payout_interval: int,
) -> RewardEffects:
    """Section 10 steps 1 to 5, following upstream ``reward::apply``.

    ``inflow`` is ``subsidy(h) + sum(fees)``. ``shares`` lists ``(miner
    commitment, weight)`` of every credited share, the block's own header
    first (section 8.6); weights are share difficulties.
    """
    # Step 1: pool += subsidy(h) + sum(fees), checked.
    pool = state.pool + inflow
    if pool > U64_MAX:
        raise ValidationError("reward-pool-overflow", "pool + inflow exceeds u64")
    # Step 2: c = mul_div(pool, min(w, 4*d), 8*32*d) with d = max(1, difficulty).
    d = max(difficulty, 1)
    denom = _sat_mul_u128(POOL_SPREAD * SHARE_RATIO, d)
    cap = _sat_mul_u128(MAX_SHARE_WEIGHT, d)
    raw = [mul_div(pool, min(w, cap), denom) for _, w in shares]
    # Step 3: scale down when the credits sum to more than the pool.
    total = sum(raw)
    if total > pool:
        raw = [mul_div(pool, r, total) for r in raw]
    # Step 4: assign in order, each capped by what remains of the pool.
    per_owner: Dict[bytes, int] = {}
    credited = 0
    for (owner, _), c in zip(shares, raw):
        c = min(c, pool - credited)
        if c == 0:
            continue  # a zero credit does not touch (or create) an account
        per_owner[bytes(owner)] = per_owner.get(bytes(owner), 0) + c
        credited += c
    touched: Dict[bytes, Optional[Account]] = {}
    for owner in sorted(per_owner):
        prior = state.accounts.get(owner)
        amount = (prior.amount if prior is not None else 0) + per_owner[owner]
        if amount > U64_MAX:
            raise ValidationError("account-overflow", "account balance exceeds u64")
        touched[owner] = Account(amount=amount, since=prior.since if prior is not None else height)
    # Step 5: pay the accounts that are due. The due set is selected from the
    # state before this block; an account both credited and paid in this block
    # is paid its updated balance.
    payouts: List[Payout] = []
    if height >= payout_interval:
        for owner, acct in state.due_accounts(height - payout_interval, MAX_PAYOUTS_PER_BLOCK):
            current = touched.get(owner) or acct
            if current.amount > 0:
                payouts.append(Payout(owner=owner, value=current.amount))
            touched[owner] = None
    return RewardEffects(
        pool=pool - credited,
        accounts=tuple(sorted(touched.items(), key=lambda item: item[0])),
        payouts=tuple(payouts),
        credited=credited,
    )


def commit_effects(state: RewardState, effects: RewardEffects) -> RewardState:
    """Return the reward state after a block (pure: ``state`` is not modified)."""
    accounts = dict(state.accounts)
    for owner, acct in effects.accounts:
        if acct is None:
            accounts.pop(owner, None)
        else:
            accounts[owner] = acct
    return RewardState(pool=effects.pool, accounts=accounts)


def block_inflow(height: int, fees: Sequence[int]) -> int:
    """Section 10 step 1 inflow: ``subsidy(h) + sum(fees)``, checked for u64 overflow."""
    total = subsidy(height) + sum(fees)
    if total > U64_MAX:
        raise ValidationError("overflow", "subsidy + fees exceeds u64")
    return total


def payout_txid(parent_hash: bytes, height: int) -> bytes:
    """Section 10.1: ``HP("Qubiqoin/payout/v1", p, u64(h))``, the txid half of payout outpoints."""
    if len(parent_hash) != 32:
        raise SpecError("bad-field", "parent hash must be 32 bytes")
    return HP(TAG_PAYOUT, bytes(parent_hash), u64(height))


def payout_outpoints(parent_hash: bytes, height: int, n_payouts: int) -> List[Tuple[bytes, int]]:
    """Section 10.1: outpoints ``(payout_txid, j)`` for payouts ``j = 0 .. n-1`` of a block.

    ``j`` is counted from zero in the block's payout order (sections 10 and 10.1).
    """
    txid = payout_txid(parent_hash, height)
    return [(txid, j) for j in range(n_payouts)]
