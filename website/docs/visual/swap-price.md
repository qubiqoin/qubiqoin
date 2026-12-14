# How Exchange calculates the QBQ price

{{visual:swap-price}}

The price beside your wallet balance is an estimate in **satoshis per QBQ**. It comes from evidence in that wallet's local Exchange book. An offer for 10 QBQ at an unusual price can appear in the book without setting the reference price. With too little settlement evidence, the wallet displays **No verified price**.

The figures below are a worked example on private test networks. The [public market]({{com}}/exchange/) lists signed requests separately. Neither requests nor matches set a verified price. The amounts in a signed contract stay fixed when the estimate changes.

## Which trades count

1. Both claims must be verified with at least six confirmations. A pending swap, a cancelled offer or a refund cannot count as a completed trade. Use **Verify spends** to refresh your records. The desktop leaves records checked more than five minutes ago out of its estimate.
2. Include settlements from the last seven days with at least 100,000 satoshis each. Exclude future timestamps, identical maker and taker IDs and conflicting copies of one trade. Identical copies count once.
3. Find each maker's median trade price. Take the median of those medians and drop individual trades more than 20% above or below it. A maker is the participant whose side appears on the offer. The taker is the other participant.
4. Require at least five remaining trades from five maker IDs spread across three or more six-hour UTC intervals. Those intervals start at midnight, 06:00, noon and 18:00 each day.

## Five trades across three intervals

At 17:00 UTC, suppose all five trades settled earlier that day with different maker and taker IDs. Each traded **2 QBQ**. Divide the Bitcoin amount by two to find the price per QBQ.

| Maker | Settlement time in UTC | BTC paid in satoshis | Satoshis per QBQ |
|---|---|---|---|
| A | 01:00 | 196,000 | 98,000 |
| B | 04:00 | 198,000 | 99,000 |
| C | 08:00 | 200,000 | 100,000 |
| D | 12:00 | 202,000 | 101,000 |
| E | 16:00 | 204,000 | 102,000 |

The middle price is 100,000. Every trade lies within the allowed range of 80,000 to 120,000. Recalculate each maker's median using only retained trades. Give each maker a weight equal to its total qualifying BTC volume, capped at twice the smallest maker's volume. The cap here is 392,000 satoshis.

The total weight is 1,000,000. Makers A and B account for 394,000. Adding C brings the running weight to 594,000, past halfway. The weighted median is therefore **100,000 satoshis per QBQ**. If the running weight landed exactly halfway, the calculation would average the two adjacent prices.

## How funded quotes change the estimate

Only active, unselected, fully funded quotes of at least 100,000 satoshis qualify. A maker quoting both sides is excluded. Keep each remaining maker's best quote within 20% of the settlement price. Require three makers on each side.

Suppose three buyers bid 103,000, 104,000 and 105,000 satoshis per QBQ. Three other makers ask 107,000, 108,000 and 109,000. The median bid is 104,000 and the median ask is 108,000. Their spread is 4% of the settlement price. A crossed pair of medians or a spread above 10% would leave the settlement price unchanged.

The midpoint is 106,000. Moving one fifth of the 6,000 difference would add 1,200. The **1% limit** allows only 1,000, so the displayed estimate becomes **101,000 satoshis per QBQ**. The next refresh starts again from settlements. It cannot repeatedly add another 1% to this adjusted result.

## Reading the confidence score

This example scores **79 out of 100**. Five makers contribute 25 points, five takers 15, three intervals 9, recent activity 20 and a qualifying two-sided book 10.

The score measures coverage. A single operator can control several keys, arrange trades or withhold evidence. Different wallets may see different tickets. Compare [the exact offer and both deposits]({{doc:visual-swap-funding}}) before approving any swap.
