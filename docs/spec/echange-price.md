# Exchanger reference price on private test networks

The Mainnet [request archive](../public-market.md) has no price. The
calculation below is for independently verified test settlements only.
No reference price authorizes a payment or changes a contract.

## Displaying Bitcoin in dollars

The optional BTC/USD estimate is independent of the QBQ reference price.
A separate collector reads spot observations from Bitstamp, Gemini and Kraken
about every 30 seconds. The relay accepts only distinct sources and positive
integer prices in cents. Each timestamp must be no later than the relay clock
and less than 120 seconds old.

For a pair, the higher price must be at most 1.02 times the lower. Use their
mean, rounded half up to a cent. For three prices, discard an outlier more
than 2% away from the median using that same ratio test. Use the median only
if the entire remaining triple meets the ratio test. Otherwise use an
agreeing pair if one outlier was discarded. An ambiguous triple or a lone
source yields no estimate. The oldest contributing timestamp determines
expiry. A cached quote cannot gain time when served again.

The optional `fx` field of `GET /v1/market` carries `version` 1,
`pair` BTC/USD, `cents` per BTC, `at` in Unix seconds and a list of `sources`.
The FX feed is independent of archived QBQ terms. These estimates do
not establish a QBQ price, prove a deposit or enter a signed cancellation.

## Mainnet history and expiry

Version 1.3.11 requires an empty `history` array, empty trading lists and a
null `price`. Earlier daily samples are no longer collected or displayed.
Only the original participants may withdraw a retained request before its
original expiry. No action can extend that deadline. An archive entry
cannot contribute to depth, volume or the private-network calculation.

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
of `at`. Include its `taker` when known. Windows test tickets supply both
`buyer_btc` and `seller_btc` keys alongside their QBQ identities. The
calculator checks for key reuse on either chain. It cannot authenticate
the input or detect an operator who uses entirely separate keys.

## Calculation

1. Require at least 100,000 satoshis per swap or quote. Ignore self-trades,
   future trades and settlements at least seven days old. Require expiry
   strictly after the observation time. Within each set, collapse identical
   IDs and exclude conflicting eligible records for the same ID.
2. Compute satoshis per QBQ with integer arithmetic, rounding to the nearest
   0.00000001 satoshi, half up. Group all swaps that share a participant
   key, including reversed roles and indirect links. A–B, B–C and C–D
   together contribute one vote. Form these groups before filtering rates.
   This conservative rule can also group unrelated customers of one dealer.
3. Take each group's BTC-weighted median price. Use the ordinary median of
   those prices as the center. Compute the median absolute deviation of
   the group prices from the center. Keep individual fills within four
   times this deviation, with a minimum radius of 10% of the center and
   a maximum of 20%. Round percentage bounds down to ticks and include
   the endpoints. At exactly half the weight, a price median averages the
   current and next prices, rounding down to a tick.
4. For each surviving group recompute the BTC-weighted median price and
   take the BTC-weighted median time, choosing the earlier time on ties.
   Require five groups across at least three six-hour UTC intervals
   beginning at 00, 06, 12 or 18 UTC. Each group contributes one time.
   Insufficient evidence returns a null price and zero confidence.
5. If more than half the remaining groups report the exact same price,
   use it. This keeps a minority with larger volumes from overruling an
   exact majority. Otherwise take the weighted median of the remaining
   group prices. Each group has the weight of its retained BTC volume
   capped at twice the smallest surviving group's total.
6. Group funded quotes separately using the same key links. Exclude groups
   quoting both sides or reusing a settlement ID or participant key from
   step 1. Take each remaining group's best bid or ask within 20% of the
   settlement median. Require at least three independent groups per side.
   Compute the median bid and median ask and ignore quotes
   if those medians cross or their spread exceeds 10% of the settlement
   price. Otherwise move one fifth of the way toward their midpoint, with
   a hard ±1% limit relative to the original settlement median. Truncate
   the movement toward zero. Recompute from settlements every time so
   repeated quote updates never compound.

The result includes the retained swap count and a 0–100 coverage indicator.
Each of the first eight groups contributes 5 points. The first five groups
also contribute 3 points each for distinct counterparties. Each of the
first five intervals contributes 3. The newest representative group time
adds 20 points minus its age in twentieths of a week, rounded down. A
qualifying two-sided book adds 10 points. This score measures coverage.
Separate addresses can belong to the same operator, and a coordinated
group can manufacture activity or withhold evidence. The score gives no
probability of fair value. A wallet whose tickets all use one local key
cannot establish an independent price by itself.

## Reproducible examples

The test fixtures use integer qubits and satoshis. These examples assume
five disjoint pairs over three intervals unless stated otherwise.

| Evidence | Result in sats per QBQ |
| --- | --- |
| Five trades at 100, each for 2,000 QBQ | 100 |
| Same trades with a common taker or a ring of reused keys | No price |
| Five trades at 100 plus three large trades at 119 | 100. The tight center keeps rates from 90 through 110 |
| Five trades at 100 plus three large trades at 110 | 100. All eight groups qualify and five agree exactly |
| Rates of 98, 99, 100, 101 and 102, with 12,000 QBQ at 100 and an extra 5,000 QBQ at 108 for that pair | 100 whether the extra 540,000 sats settle in one fill or five equal pieces |
| Five trades at 100 plus three independent bids at 110 and three independent asks at 112 | 101 after the adjustment limit |

Splitting a qualifying transfer at the same rate and time preserves its
weight. A split into subminimum transfers can remove evidence. The retained
fill count can change independently of confidence and price.

Run `node --test apps/qubiqoin-wallet/tests/price.test.mjs` to check the
calculation and the rejection cases.
