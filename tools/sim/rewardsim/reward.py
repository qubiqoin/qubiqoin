"""Exact integer port of upstream `crates/krypton-core/src/reward.rs`.

`mul_div` (reward.rs:104-118) and `apply` (reward.rs:139-207) are reproduced
operation for operation: same order of shares, same caps, same proportional
scaling, same per-share clamp to what is left of the pool, same payout rule.
Python integers are unbounded, so every place where Rust saturates or checks a
fixed-width integer is written out explicitly.
"""

from __future__ import annotations

from .params import (
    MAX_PAYOUTS_PER_BLOCK,
    MAX_SHARE_WEIGHT,
    POOL_SPREAD,
    SHARE_RATIO,
    U64_MAX,
    U128_MAX,
)

_LIMIT = 1 << 63


class RewardError(Exception):
    """A block whose rewards cannot be applied (CoreError::Invalid upstream)."""


def share_difficulty(block_difficulty: int) -> int:
    """Difficulty a share must meet (reward.rs:100-102)."""
    return max(block_difficulty // SHARE_RATIO, 1)


def mul_div(a: int, b: int, c: int) -> int:
    """`a * b / c` exactly as upstream (reward.rs:106-118).

    b and c are shifted right together until both are below 2^63. Shifting one
    bit at a time, as upstream does, is the same as shifting once by the number
    of excess bits of the larger of the two.
    """
    if c == 0:
        return 0
    if b >= _LIMIT or c >= _LIMIT:
        k = max(b.bit_length(), c.bit_length()) - 63
        b >>= k
        c >>= k
        if c == 0:
            return 0
    return a * b // c


class Account:
    """Unpaid credit of one miner (reward.rs:28-33)."""

    __slots__ = ("amount", "since")

    def __init__(self, amount: int, since: int):
        self.amount = amount
        self.since = since

    def __eq__(self, other):
        return (
            isinstance(other, Account)
            and self.amount == other.amount
            and self.since == other.since
        )

    def __repr__(self):
        return f"Account(amount={self.amount}, since={self.since})"


class Effects:
    """Result of `apply` (RewardEffects, reward.rs:128-137).

    `per_owner`, `scaled`, `pool_before` and `share_credits` are not part of the
    upstream struct; they expose intermediate values of the same computation
    for measurement (`share_credits[i]` is the credit of `shares[i]`).
    """

    __slots__ = (
        "pool", "accounts", "payouts", "credited",
        "per_owner", "scaled", "pool_before", "share_credits",
    )

    def __init__(self, pool, accounts, payouts, credited, per_owner, scaled, pool_before, share_credits):
        self.pool = pool
        self.accounts = accounts
        self.payouts = payouts
        self.credited = credited
        self.per_owner = per_owner
        self.scaled = scaled
        self.pool_before = pool_before
        self.share_credits = share_credits


class Ledger:
    """In-memory reward state (the `Mem` RewardView of the upstream tests)."""

    def __init__(self, pool: int = 0, accounts: dict | None = None):
        self._pool = pool
        self.accounts: dict = accounts if accounts is not None else {}

    def pool(self) -> int:
        return self._pool

    def account(self, owner):
        return self.accounts.get(owner)

    def due_accounts(self, max_since: int, limit: int):
        """Accounts with since <= max_since ordered by (since, owner), at most limit."""
        v = [(o, a) for o, a in self.accounts.items() if a.since <= max_since]
        if not v:
            return v
        v.sort(key=lambda oa: (oa[1].since, oa[0]))
        return v[:limit]

    def commit(self, fx: Effects) -> None:
        self._pool = fx.pool
        accounts = self.accounts
        for o, a in fx.accounts:
            if a is None:
                accounts.pop(o, None)
            else:
                accounts[o] = a

    def unpaid(self) -> int:
        return sum(a.amount for a in self.accounts.values())


def apply(view, height: int, difficulty: int, inflow: int, shares, payout_interval: int) -> Effects:
    """Applies a block's rewards (reward.rs:139-207).

    `shares` lists (owner, weight) of every share the block credits, the block's
    own header first; weights are the difficulties the shares were mined at.
    """
    pool = view.pool() + inflow
    if pool > U64_MAX:
        raise RewardError("reward pool overflow")
    if difficulty < 1:
        difficulty = 1
    denom = min(POOL_SPREAD * SHARE_RATIO * difficulty, U128_MAX)  # saturating_mul
    cap = min(MAX_SHARE_WEIGHT * difficulty, U128_MAX)             # saturating_mul

    # raw credit of every share; equal weights give equal credits, so the value is
    # computed once per distinct weight (same result, fewer multiplications).
    memo: dict = {}
    raw = []
    for _, w in shares:
        r = memo.get(w)
        if r is None:
            r = mul_div(pool, w if w < cap else cap, denom)
            memo[w] = r
        raw.append(r)
    total = sum(raw)
    scaled = total > pool
    if scaled:
        memo = {}
        out = []
        for r in raw:
            x = memo.get(r)
            if x is None:
                x = mul_div(pool, r, total)
                memo[r] = x
            out.append(x)
        raw = out

    per_owner: dict = {}
    share_credits = []
    credited = 0
    for (owner, _), c in zip(shares, raw):
        left = pool - credited
        if c > left:
            c = left
        share_credits.append(c)
        if c == 0:
            continue
        per_owner[owner] = per_owner.get(owner, 0) + c
        credited += c

    state: dict = {}
    for owner in sorted(per_owner):
        c = per_owner[owner]
        a = view.account(owner)
        a = Account(a.amount, a.since) if a is not None else Account(0, height)
        a.amount += c
        if a.amount > U64_MAX:
            raise RewardError("account overflow")
        state[owner] = a

    payouts = []
    if height >= payout_interval:
        for owner, a in view.due_accounts(height - payout_interval, MAX_PAYOUTS_PER_BLOCK):
            cur = state.get(owner)
            if cur is not None:
                a = cur
            if a.amount > 0:
                payouts.append((owner, a.amount))
            state[owner] = None

    return Effects(
        pool=pool - credited,
        accounts=sorted(state.items(), key=lambda kv: kv[0]),
        payouts=payouts,
        credited=credited,
        per_owner=per_owner,
        scaled=scaled,
        pool_before=pool,
        share_credits=share_credits,
    )
