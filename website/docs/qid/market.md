# The name market and its limits

Names can be offered for sale and bid for without any marketplace company. The "market" is a set of half-signed transactions that DNA pass to each other. This page says what that is, and what it is not. DNA is what QUBIQOIN Network calls a node.

## What a listing is

A listing is a partially signed transaction plus an expiry.

- An **ask** is a seller's offer: the name record as input and one output that pays the seller, signed by the seller so that a buyer can complete it.
- A **bid** is a buyer's offer for a name, in the same form from the other side.

Completing a listing produces an ordinary transaction: the atomic sale described on [transfers and atomic sales]({{doc:qid-sales}}). The market adds no rule to consensus. It only spreads offers.

## How offers travel

{{include:docs/spec/api.md#6. Relay of name-market messages}}

In practice:

- A DNA that receives an offer checks it against its own chain: the name is active, the input is the name's current record, and the signatures present are valid. Invalid offers are dropped, not relayed.
- Offers are relayed with a size limit and a rate limit per peer.
- There is no central order book. Each DNA knows the offers it has received.

## What the website shows

The market page of qubiqoin.com shows what **one** DNA has received. A wallet shows the same kind of data from its own DNA. Two observers can see different sets of offers, and neither is the whole market.

## What the market does not do

- **No custody.** Nobody holds the name or the money. Both stay with their owners until the sale transaction is mined.
- **No matching engine.** Nothing pairs a bid with an ask. A person or a wallet completes an offer.
- **No fee to the project.** A sale pays the seller and the ordinary transaction fee, which goes to the reward pool.
- **No price guarantee.** A listed price is what one person asks. It is not a valuation.
- **No history of unfilled offers.** Offers that expire are gone.
- **No dispute process.** A completed sale is final.

## Limits to be aware of

**Offers can be withdrawn only on the chain.** A signed ask stays valid until the name record is spent or the offer expires. Telling a DNA to forget it does not make other DNA forget it. To withdraw for certain, the seller updates the name, which spends the record.

**Listings can be faked in the sense that matters to a buyer.** A valid ask proves that the owner signed it. It does not prove that the name is worth the price, or that it is the name you think it is. Read the name character by character. See [name rules and look-alike names]({{doc:qid-rules}}).

**Wash sales are possible.** Anyone can sell a name to themselves at any price. The list of confirmed sales shows what was paid on the chain, and cannot show whether buyer and seller were different people. A "last sale price" is therefore weak evidence.

**An ask is open to anyone who sees it, until the sale is confirmed** (security audit finding QBQ-C-4). The seller's signature covers the seller's input and the payment to the seller, and names no buyer. A completed sale carries that signature in the open, so anyone who sees it in the mempool, a miner included, can reuse it with funds and a new record of their own and have that transaction mined instead. The seller is paid in full either way; the first buyer's transaction becomes invalid, the first buyer pays nothing and gets nothing, and the name goes to the other party. No rule of consensus prevents this, and none is meant to. A buyer should treat the name as theirs only once the sale is confirmed, and pay or promise nothing outside the transaction before that. A seller who wants one particular buyer uses the two-round sale to a chosen buyer described on [transfers and atomic sales]({{doc:qid-sales}}) instead of an ask.

**Availability depends on relay.** An offer reaches the DNA it reaches. A seller who wants to be seen should publish through a well-connected DNA.

## What the API offers

| Route | Returns |
|---|---|
| `GET /v1/names/market` | Listings and offers known to this DNA: name, kind (ask or bid), price, expiry, and the partially signed transaction |
| `POST /v1/names/market` | Publishes a listing or offer. It is validated before relay |
| `GET /v1/names/sales` | Confirmed transfers that paid the previous owner in the same transaction. Archive DNA only |

See the [REST reference]({{doc:api-rest}}).

## Status

{{#prelaunch}}Pre-launch: no name exists, so there is no market. The market page shows "Network data unavailable" and invents nothing.{{/prelaunch}}{{#launched}}The market page shows live data from one DNA.{{/launched}}

## Related

- [Sighash flags]({{doc:tx-sighash}})
- [PSQT]({{doc:spec-psqt}})
