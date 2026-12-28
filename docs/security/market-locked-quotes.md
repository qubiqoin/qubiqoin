# What a locked QBQ / BTC quote proves

**Scope as of 1.3.12.** This is an engineering description of relay checks, not an independent audit. A quote is evidence the relay recently observed one qualifying owner-controlled output. A reservation closes two quotes. The owner alone retains spending authority when the lock matures. The other party receives no enforceable right to the funds.

## From wallet to book

```mermaid
flowchart LR
  A[Signed terms] --> B{Owner and intent valid?}
  B -->|Yes| C{Unused outpoint?}
  C -->|Yes| D{Both observers ready?}
  D -->|Yes| E{Exact output and lock?}
  E -->|Six confirmations| F[Save listing]
  F --> G[Recheck for display]
  G --> H{Fresh and unspent?}
  H -->|Yes| I[Show quote]
  H -->|No| J[Hide quote]
  I --> K[Owner cancels]
  I --> L[Expiry]
  I --> M[Opposite quote and signed reservation]
  M --> N[Recheck both outputs]
  N --> O[Close both records together]
```

The [terms and intents](../../crates/qubiqoin-wallet-core/src/locked_quote.rs) bind network identifiers, side, owner, transaction ID and output index, exact amounts, creation, expiry and unlock times. The action signature also commits to its time and, for a reservation, the opposite quote ID. A signature over a quote cannot be submitted as an on-chain spend. Old V1 messages cannot list a V2 quote.

The [relay](../../apps/qubiqoin-market/src/collateral.rs) authenticates submissions regardless of client. It never relies on a balance supplied by the wallet. Minimum totals are 0.001 QBQ and 0.00002000 BTC. The lifetime is 10 minutes to 30 days. The output must remain locked past expiry. The chain median time must still precede expiry and unlock. The 49-day seller rule compares the encoded unlock time with admission time. Chain clocks differ from wall time.

| Side | Evidence at the relay | What does not qualify |
| --- | --- | --- |
| Sell QBQ | [Local synchronized Mainnet node](../../apps/qubiqoin-market/src/collateral/qbq.rs), exact single-owner timestamp policy, value, confirmation depth, stable tip, unspent status and matching key proof | A balance, a height-based Vault or fewer than 49 days remaining at admission |
| Buy QBQ | [Bitcoin observer](../../apps/qubiqoin-market/src/collateral/esplora.rs), exact value and P2WSH output with a single owner and absolute time lock, compact ownership signature, confirmations and unspent status | A regular Bitcoin payment address, a transaction ID by itself or a different script |

The built-in Vault creator uses block heights. A compatible imported, backed-up timestamp descriptor is required for a sell quote. The Windows wallet can identify an existing qualifying BTC lock for its key from the supplied terms. **It does not create or recover that Bitcoin output.** A seed by itself does not record a custom script or time. Keep the original descriptor or witness script, exact output reference, signing keys and compatible spending software. Do not fund a new lock for this book.

## Bitcoin trust model

The production observer uses two public [Esplora API](https://github.com/Blockstream/esplora/blob/master/API.md) services, Blockstream and mempool.space. It checks agreement on chain identity, tip and transaction evidence, reconstructs headers, verifies their proof of work, checks transaction inclusion against the Merkle root, decodes the output and queries whether it was spent. It checks the tip again. A failure or disagreement prevents admission.

The relay does not validate a complete Bitcoin header chain, cumulative work or consensus history. It depends on providers for chain selection, history, height, time and current spend information. Correlated failures or false responses can mislead both. Providers can see transaction and outpoint queries from the relay. Public quotes link keys or commitments, times, prices and outputs. The relay can omit records. The website and Chrome report its observations.

## Read the result

- [GET /v1/market/locked](https://api.qubiqoin.com/v1/market/locked) returns separate readiness flags and recently checked rows. The refresh target is 15 seconds. Evidence ages out after 25 seconds. A slow observer, high load, provider rate limit, reorganization or outage can hide valid rows. Absence does not prove cancellation.
- `GET /v1/market/locked/{id}` reports recorded, reserved, cancelled or expired through 24 hours after quote expiry. Recorded means a saved listing, even if its evidence is currently stale. A failed lookup leaves the result unknown. A reservation identifies the opposite record.
- A cancellation requires the owner's signature and the relay. It does not need the other owner or an available chain observer. Cancellation cannot remove a lock.
- The [single-writer journal](../../apps/qubiqoin-market/src/collateral/journal.rs) keeps the outpoint unavailable for relisting through maturity, even after cancellation. This is local to this relay. Other services can operate their own books. The journal is not consensus.

## Why automatic settlement remains unavailable

A time lock restricts when its owner can spend. It cannot condition a payment on delivery of a different currency. Neither this book nor its reservations implement a reciprocal hash lock. No refund transaction, automatic recovery, execution price or final trade follows. A third party asking for a direct payment to complete a reservation can keep that payment.

The separate [two-chain lab](../swap-v3.md#remaining-risks) documents risks including a secret disclosed by an unconfirmed claim, competing refunds and missed recovery windows. Production settlement needs separate contracts, live observation of both spends, recovery after outages and tested recovery before funds are put at risk. Do not use a quote as proof of payment.
