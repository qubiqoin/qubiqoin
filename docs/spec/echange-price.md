# Echange reference price

The wallet displays a reference in satoshis per QBQ. The reference never
authorizes a payment, changes a contract or selects an exchange rate for a
swap. A user reviews the actual amounts of the chosen offer.

## Evidence

The caller of `referencePrice(trades, offers, nowSeconds)` must first verify
both chains, including the actual amounts, funding outputs, counterparties,
contract terms and settlement status. Remove orphaned settlements after a
reorganization. Remove cancelled, expired, spent and insufficiently funded
offers. Count each funding output once. Never promote locally typed orders,
unverified announcements or cancellations to settlements.

Use canonical, stable IDs derived from the settlement or funded output and
canonical participant identities. IDs are nonempty printable ASCII strings
without spaces up to 512 characters. Amounts are positive JSON integers in
qubits and satoshis within each chain's nominal supply. Times are integer
Unix seconds. A trade includes `id`, `maker`, `taker`, `at`, `qbq_qubits`
and `btc_sats`. An offer has `side` (buy or sell QBQ) and `expires` in place
of `taker` and `at`.

## Calculation

1. Require at least 100,000 satoshis per swap or quote. Ignore self-trades,
   future trades and settlements at least seven days old. Require expiry
   strictly after the observation time. Within each set, collapse identical
   IDs and exclude conflicting eligible records for the same ID.
2. Compute satoshis per QBQ with integer arithmetic, rounding to the nearest
   0.00000001 satoshi, half up. Take the median price for each maker, then
   the median of those medians. Discard settlements outside 80–120% of this
   center. An even median uses the middle pair's mean rounded down to a tick.
3. Require at least five remaining swaps from five distinct makers across
   at least three six-hour UTC intervals beginning at 00, 06, 12 or 18 UTC.
   Otherwise return a null price with zero confidence. An offer alone
   cannot establish a reference.
4. Recompute each maker's median of retained fills. Weight that price by
   the maker's total retained BTC volume, capped at twice the smallest
   participating maker's total. Use the weighted median. If the cumulative
   weight reaches exactly half, average this and the next price, rounding down.
5. Exclude makers quoting both sides. Take each remaining maker's best
   bid or ask within 20% of the settlement median. Require at least three
   makers per side. Compute the median bid and median ask and ignore quotes
   if those medians cross or their spread exceeds 10% of the settlement
   price. Otherwise move one fifth of the way toward their midpoint, with
   a hard ±1% limit relative to the original settlement median. Truncate
   the movement toward zero. Recompute from settlements every time so
   repeated quote updates never compound.

The result includes the retained swap count and a 0–100 coverage indicator.
Each of the first eight makers contributes 5 points. Each of the first five
takers and first five intervals contributes 3. The newest qualifying swap
adds 20 points minus its age in twentieths of a week, rounded down. A
qualifying two-sided book adds 10 points. This score measures coverage.
Separate addresses can belong to the same operator, and a coordinated
group can manufacture activity or withhold evidence. The score gives no
probability of fair value. The preview has no mainnet price feed.

Run `node --test apps/qubiqoin-wallet/tests/price.test.mjs` to check the
calculation and the rejection cases.
