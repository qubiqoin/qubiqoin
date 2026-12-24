# How the Exchanger calculates the QBQ price

{{visual:swap-price}}

On private test networks, Windows Exchanger can estimate a reference price in **satoshis per QBQ** from the wallet’s local swap records. With too little independent settlement evidence, the wallet displays **No verified price**.

The [public market]({{com}}/exchange/) has no mainnet settlements or verified price. A signed request, a match or a Quick Swap calculation cannot establish one. The amounts in a signed contract stay fixed when the estimate changes.

## Which trades count

1. Both claims must be verified with at least six confirmations. A pending swap, a cancelled offer or a refund cannot count as a completed trade. Use **Verify spends** to refresh your records. The desktop leaves records checked more than five minutes ago out of its estimate.
2. Include settlements from the last seven days with at least 100,000 satoshis each. Exclude future timestamps, identical maker and taker IDs and conflicting copies of one trade. Identical copies count once.
3. Group trades that share a QBQ participant or Bitcoin key, even if the same person changes sides. The maker lists an offer and the taker accepts it. If A trades with B and B trades with C, both trades belong to one group. A wallet that uses the same key on every ticket has only one group.
4. Find each group’s median price weighted by satoshis traded. The middle of those group prices is the center. Measure how far each group price sits from the center and take the median of those distances. Keep individual trades within four times that distance, using at least 10% and at most 20% of the center as the allowed distance. Filtering never breaks a group into more votes.
5. Require at least five remaining groups across three or more six-hour UTC intervals beginning at midnight, 06:00, noon and 18:00. Each group contributes one representative time, the BTC-weighted median of its remaining settlement times. An exact tie uses the earlier time.

## Five trades across three intervals

At 17:00 UTC, suppose five independent pairs settled earlier that day without reusing any keys. Each traded **2 QBQ**. Divide the Bitcoin amount by two to find the price per QBQ.

| Maker | Settlement time in UTC | BTC paid in satoshis | Satoshis per QBQ |
|---|---|---|---|
| A | 01:00 | 196,000 | 98,000 |
| B | 04:00 | 198,000 | 99,000 |
| C | 08:00 | 200,000 | 100,000 |
| D | 12:00 | 202,000 | 101,000 |
| E | 16:00 | 204,000 | 102,000 |

The middle price is 100,000. The median distance from the center is 1,000. Four times that distance is 4,000, so the 10% minimum applies. Every trade lies within the allowed range of **90,000 to 110,000**.

Recalculate each group’s weighted median using only retained trades. If more than half the groups agree on the exact same rate, use that rate. Otherwise give each group a weight equal to its total qualifying BTC volume, capped at twice the smallest group’s volume. The cap here is 392,000 satoshis.

The total weight is 1,000,000. Makers A and B account for 394,000. Adding C brings the running weight to 594,000, past halfway. The weighted median is therefore **100,000 satoshis per QBQ**. If the running weight landed exactly halfway, the calculation would average the two adjacent prices.

## How funded quotes change the estimate

Only active, unselected, fully funded quotes of at least 100,000 satoshis qualify. Group linked quotes separately. Exclude groups that quote both sides or reuse a settlement ID or participant key from the eligible swaps. Keep each remaining group’s best quote within 20% of the settlement price. Require three independent groups on each side.

Suppose three buyers bid 103,000, 104,000 and 105,000 satoshis per QBQ. Three other makers ask 107,000, 108,000 and 109,000. The median bid is 104,000 and the median ask is 108,000. Their spread is 4% of the settlement price. A crossed pair of medians or a spread above 10% would leave the settlement price unchanged.

The midpoint is 106,000. Moving one fifth of the 6,000 difference would add 1,200. The **1% limit** allows only 1,000, so the displayed estimate becomes **101,000 satoshis per QBQ**. The next refresh starts again from settlements. It cannot repeatedly add another 1% to this adjusted result.

## Reading the confidence score

This example scores **79 out of 100**. Five independent groups contribute 25 points, their distinct counterparties 15, three intervals 9, recent activity 20 and a qualifying two-sided book 10. Splitting a trade into smaller qualifying fills at the same time and price adds no coverage.

The score measures coverage. A single operator can control several keys, arrange trades or withhold evidence. Different wallets may see different tickets. Compare [the exact offer and both deposits]({{doc:visual-swap-funding}}) before approving any swap.
