# Amounts, precision and confirmations

Two things an integration must get right on the first day: how to represent money without losing any, and how long to wait before trusting a payment. The first has an exact answer. The second is a judgment, and this page marks it as one.

## Units

| Unit | Value |
|---|---|
| 1 QBQ | {{spec:qubit_per_qbq}} qubit |
| 1 qubit | 0.00000001 QBQ, the smallest amount |
| Largest possible amount | {{spec:max_supply}} qubit, the nominal cap of 21,000,000 QBQ |

Consensus counts only in qubit, as unsigned 64-bit integers. The largest amount, 2.1 × 10^15, is below 2^53, so it also fits exactly in a JavaScript number. That is a coincidence to be aware of, not a reason to use floating point.

## How each interface writes amounts

| Interface | Form | Example for 1.5 QBQ |
|---|---|---|
| REST | Integer, in qubit | `150000000` |
| JSON-RPC | Decimal QBQ with exactly eight fractional digits | `1.50000000` |

The two differ on purpose: REST is the native interface, and JSON-RPC follows Bitcoin Core so that existing clients work.

## Rules that prevent lost money

- **Never use binary floating point for amounts.** `0.1 + 0.2` is not `0.3` in a float. Parse JSON-RPC amounts as decimal strings or with a decimal type, and convert to integer qubit at once.
- **Store qubit as integers.** A 64-bit integer column, not a float and not a decimal with fewer than eight places.
- **Convert at the edges only.** Arithmetic in qubit; QBQ only for display and for the JSON-RPC boundary.
- **Round nothing silently.** An amount with more than eight fractional digits is an error, not something to round.
- **Check your JSON parser.** Many parse every number as a double. For JSON-RPC amounts that is exact only by luck; configure the parser to keep the literal text.
- **Difficulty and share difficulty are decimal strings** in the API, because they are 128-bit numbers. Do not parse them as numbers.

## What consensus fixes about waiting

One rule only:

- **A reward output can be spent {{spec:maturity.mainnet}} blocks after the block that paid it** on mainnet. This is a consensus rule, not advice. Testnet uses {{spec:maturity.testnet}} and devnet {{spec:maturity.devnet}}.

Everything else about confirmations is policy that you choose.

## Guidance on confirmations

**This is guidance, not a rule, and it is not a promise of safety.** The network has not launched; there is no history of reorganizations to learn from.

What the integration guide in the repository says:

{{include:docs/integration/exchanges.md#6. Reorganizations and confirmations}}

## How to think about the number

- **Blocks come every {{spec:target_spacing}} seconds, not every ten minutes.** Six confirmations are about six minutes of work, not an hour. Depth counted in blocks means ten times less work than the same count on Bitcoin, at the same hashrate value.
- **What protects a payment is the cost of redoing the work**, which depends on the network's hashrate and on how easily that hashrate can be rented. For a new network mined on general-purpose hardware, both arguments point towards waiting longer.
- **Scale with the amount.** A small payment can be credited sooner than a large one. Many integrations use a table by value.
- **Watch for signs of trouble.** A DNA that reports few peers, or a recent deep reorganization, is a reason to wait longer whatever the table says. DNA is what QUBIQOIN Network calls a node.

## Unconfirmed transactions

An unconfirmed transaction is a statement of intent. It can be replaced: the relay policy allows replacement by fee for any transaction. Never credit a deposit that has no confirmation.

{{include:docs/integration/exchanges.md#4.3 Unconfirmed deposits}}

## Reorganizations in your own records

- Key deposits by transaction identifier **and** block hash, not by height.
- When the block at a height changes, re-examine every deposit above the fork point.
- A deposit can lose confirmations. Your ledger must be able to take a credit back, or you must not credit before the depth you chose.

## Related

- [The three differences from Bitcoin]({{doc:int-differences}})
- [Exchange integration guide]({{doc:exchanges}})
- [Long-term security when the subsidy shrinks]({{doc:money-longterm}})
