# Exchanger reference price

The wallet displays a reference in satoshis per QBQ. The reference never
authorizes a payment, changes a contract or selects an exchange rate for a
swap. A user reviews the actual amounts of the chosen offer. The public
mainnet board has no settlements and no verified price. Requests, matches
and Quick Swap combinations provide no evidence for this calculation.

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
Clients check the timestamp again. The displayed total in dollars is
`btc_sats × cents ÷ 10,000,000,000`. The per-QBQ display uses
`btc_sats × cents ÷ (100 × qbq_qubits)`. An estimate never enters the
signed terms. A request may show a dollar value even when there is no
verified QBQ price. A misleading or unavailable relay can affect the
display, so review both exact asset amounts independently.

## Indicative bid and ask history

The optional `history` array in `GET /v1/market` covers at most 30 UTC
days including today, in ascending order. Each row stores the UTC midnight
`day` and observation time `at` in Unix seconds. The nullable `bid` and
`ask` objects contain exact `qbq_qubits` and `btc_sats` totals from the
highest open buy request and lowest open sell request respectively.
The latest observation for a given day replaces the previous one. A daily
observation can outlive the underlying request and cannot be matched.

The 7D and 30D chart periods include today and six or 29 preceding calendar
days. Lines connect only adjacent observed dates. Dollar charts use only
the sampled `fx_cents` and `fx_at` if that quote was current at `at`.
They never substitute a later price. The proportion bar reports each
side’s share of the current total open QBQ quantity. The displayed buy
share is rounded to a tenth of a percent, with the sell share as its
complement. An empty book has no ratio. Neither history nor the
proportions enter the verified price calculation below.

## Signed request lifetime

For a version 1 publication, `600 ≤ expires − created ≤ 2,592,000` in
Unix seconds. All times are signed. Matches and cancellations repeat
the maker’s exact expiry and both amounts. A 90-second clock tolerance
on action creation does not extend expiry. Existing one-day requests
remain unchanged. No contract or payment rule depends on this interval.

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
