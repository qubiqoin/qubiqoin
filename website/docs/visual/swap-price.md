# How the Exchanger calculates the QBQ price

{{visual:swap-price}}

The [public market]({{com}}/exchange/) lists signed requests to buy or sell QBQ for BTC. A request, a match or a Quick Swap calculation cannot establish a verified trade price. Mainnet settlement is disabled.

## Read the homepage chart

Open [Prices]({{com}}/#prices). The lowest ask is the smallest amount a seller requests for one QBQ. The highest bid is the largest amount a buyer offers. An empty side means there is no open request on that side.

The panel shows USD estimates above BTC prices when a fresh BTC/USD quote is available. For example, a seller requesting 0.00036000 BTC for 120 QBQ asks **0.00000300 BTC per QBQ**. At an illustrative $50,000 per BTC, that works out to **$0.15 per QBQ**. The signed QBQ and BTC amounts stay fixed when the dollar estimate changes.

- **QBQ / BTC** shows each day’s last observed ask and bid. Each USD conversion uses the quote recorded with that observation. If any displayed request lacks a valid quote, the entire selected period uses BTC per QBQ. Days without observations remain blank.
- **BTC / USD** shows completed daily Bitcoin closes. Today’s point requires a fresh live quote. A current conversion needs at least two consistent sources and expires after two minutes.

Choose **7D** or **30D**. Move the pointer across the chart, touch a date or focus the chart and press the left and right arrow keys to inspect daily observations. Dates use UTC.

## Private test networks

On QBQ devnet and Bitcoin regtest, Windows Exchanger can estimate a separate reference price from the wallet’s local swap records. With too little independent settlement evidence, the wallet displays **No verified price**.

## Which trades count

1. Both claims must be verified with at least six confirmations. A pending swap, a cancelled offer or a refund cannot count as a completed trade. Use **Verify spends** to refresh your records. The desktop leaves records checked more than five minutes ago out of its estimate.
2. Include settlements from the last seven days with at least 0.00100000 BTC each. Exclude future timestamps, identical maker and taker IDs and conflicting copies of one trade. Identical copies count once.
3. Group trades that share a QBQ participant or Bitcoin key, even if the same person changes sides. The maker lists an offer and the taker accepts it. If A trades with B and B trades with C, both trades belong to one group. A wallet that uses the same key on every ticket has only one group.
4. Find each group’s median price weighted by BTC traded. The middle of those group prices is the center. Measure how far each group price sits from the center and take the median of those distances. Keep individual trades within four times that distance, using at least 10% and at most 20% of the center as the allowed distance. Filtering never breaks a group into more votes.
5. Require at least five remaining groups across three or more six-hour UTC intervals beginning at midnight, 06:00, noon and 18:00. Each group contributes one representative time, the BTC-weighted median of its remaining settlement times. An exact tie uses the earlier time.

## Five trades across three intervals

At 17:00 UTC, suppose five independent pairs settled earlier that day without reusing any keys. Each traded **2 QBQ**. Divide the Bitcoin amount by two to find the price per QBQ.

| Maker | Settlement time in UTC | BTC paid | BTC per QBQ |
|---|---|---|---|
| A | 01:00 | 0.00196000 | 0.00098000 |
| B | 04:00 | 0.00198000 | 0.00099000 |
| C | 08:00 | 0.00200000 | 0.00100000 |
| D | 12:00 | 0.00202000 | 0.00101000 |
| E | 16:00 | 0.00204000 | 0.00102000 |

The middle price is 0.00100000 BTC per QBQ. The median distance from the center is 0.00001000 BTC. Four times that distance is 0.00004000 BTC, so the 10% minimum applies. Every trade lies within the allowed range of **0.00090000 to 0.00110000 BTC per QBQ**.

Recalculate each group’s weighted median using only retained trades. If more than half the groups agree on the exact same rate, use that rate. Otherwise give each group a weight equal to its total qualifying BTC volume, capped at twice the smallest group’s volume. The cap here is 0.00392000 BTC.

The total weight is 0.01000000 BTC. Makers A and B account for 0.00394000 BTC. Adding C brings the running weight to 0.00594000 BTC, past halfway. The weighted median is therefore **0.00100000 BTC per QBQ**. If the running weight landed exactly halfway, the calculation would average the two adjacent prices.

## How funded quotes change the estimate

Only active, unselected, fully funded quotes of at least 0.00100000 BTC qualify. Group linked quotes separately. Exclude groups that quote both sides or reuse a settlement ID or participant key from the eligible swaps. Keep each remaining group’s best quote within 20% of the settlement price. Require three independent groups on each side.

Suppose three buyers bid 0.00103000, 0.00104000 and 0.00105000 BTC per QBQ. Three other makers ask 0.00107000, 0.00108000 and 0.00109000 BTC per QBQ. The median bid is 0.00104000 BTC and the median ask is 0.00108000 BTC. Their spread is 4% of the settlement price. A crossed pair of medians or a spread above 10% would leave the settlement price unchanged.

The midpoint is 0.00106000 BTC per QBQ. Moving one fifth of the 0.00006000 BTC difference would add 0.00001200 BTC. The **1% limit** allows only 0.00001000 BTC, so the displayed estimate becomes **0.00101000 BTC per QBQ**. The next refresh starts again from settlements. It cannot repeatedly add another 1% to this adjusted result.

## Reading the confidence score

This example scores **79 out of 100**. Five independent groups contribute 25 points, their distinct counterparties 15, three intervals 9, recent activity 20 and a qualifying two-sided book 10. Splitting a trade into smaller qualifying fills at the same time and price adds no coverage.

The score measures coverage. A single operator can control several keys, arrange trades or withhold evidence. Different wallets may see different tickets. Compare [the exact offer and both deposits]({{doc:visual-swap-funding}}) before approving any swap.
