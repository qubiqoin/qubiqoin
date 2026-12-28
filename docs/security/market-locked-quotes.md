# What a locked QBQ / BTC quote proves

**Scope as of 1.3.15.** This engineering note describes the Windows wallet and relay checks. No independent audit has been completed. An open quote means that the relay recently observed one qualifying owner-controlled output. A reservation closes two quotes. The owner alone retains spending authority when the lock matures. The other party receives no enforceable right to the funds.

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

## Balance funding and recovery in Windows

The [native wallet](../../apps/qubiqoin-wallet/src/market/funding.rs) can prepare a new deposit for a quote. The [older listing path](../../apps/qubiqoin-wallet/src/market/locked.rs) still takes an existing qualifying output. Neither path gives the relay a spending key.

| Property | New QBQ sale lock | New Bitcoin buy lock |
| --- | --- | --- |
| Input source | Spendable confirmed coins on a synchronized local Full DNA | Up to eight confirmed built-in Bitcoin outputs, excluding locally reserved inputs |
| Owner | One receive key belonging to the selected wallet | Built-in compressed Bitcoin public key |
| Output | Single-key policy with an absolute timestamp | Native P2WSH with an absolute timestamp, CHECKLOCKTIMEVERIFY, DROP and the owner's signature check |
| Threshold | Review time plus 50 days | Review time plus the requested quote lifetime plus 24 hours |
| Return | A signed sweep to the same owner's single-key address | A signed spend to the same owner's built-in P2WPKH address |

The [QBQ planner](../../apps/qubiqoin-wallet/src/plans/collateral.rs) estimates the largest single deposit after its fee. It checks the wallet's fee ceiling and requires enough principal to pay the return fee and leave a usable output. Before signing, the native wallet encrypts the descriptor and owner key path, saves a separate `.qbqdesc` file and verifies its decrypted contents. The wallet verifies the signed return against the exact proposed output at the future median time. Before submitting it later, the wallet must still check the actual unspent output and the current chain rules.

The [Bitcoin planner](../../apps/qubiqoin-wallet/src/bitcoin/collateral.rs) uses two satoshis per virtual byte with conservative size estimates. The return spends output zero and pays a fixed fee of 0.00000226 BTC. Both fees together must fit within one quarter of the lock amount. The Bitcoin spending condition is an absolute lock. Timestamp finality requires the median of the prior 11 blocks to be strictly greater than the transaction's lock time. [BIP 65](https://github.com/bitcoin/bips/blob/master/bip-0065.mediawiki) and [BIP 113](https://github.com/bitcoin/bips/blob/master/bip-0113.mediawiki).

### What survives a restart

1. **Review lock** shows the debit, funding fee, return fee, net return and unlock time. **Addresses and recovery** includes the contract and owner destination. One password approval with **Lock** authorizes the reviewed deposit. The native wallet checks the selected wallet, review token and deposit ID and signs locally.
2. The wallet writes an encrypted return to `quote-backups/<wallet-id>/QBQ-<deposit-id>.qbqlock` under its network data directory. It reads the file back, decrypts it and checks the signed return before attempting submission. It refuses to replace an existing backup at this path. The backup lacks funding authorization and permission to publish. A saved file can outlive a failed submission. Check the original deposit ID before another attempt.
3. After six confirmations, the active unlocked wallet can try to list the exact output within the initial 24-hour window. The seller's extra day allows time to retain the 49 days required at admission. The listing uses the requested lifetime from the time the wallet prepares the listing. An unsuccessful listing cannot reverse a deposit.
4. The wallet checks for maturity independently of any quote, reservation or cancellation. It needs to be open, unlocked, connected and on the correct wallet. The QBQ return needs synchronized Full DNA. Bitcoin uses Blockstream. When both the local clock and the relevant chain permit, the wallet can submit the signed return. Submission alone does not establish confirmation.
5. A user moving machines must restore the original wallet, synchronize its keys and import the corresponding file under **Locks and returns**. The wallet verifies the owner, expected input, destination and signed transaction. Import cannot publish a quote or initiate another deposit. Compare the deposit and return IDs to independent records.

The live records in `quote-returns` and the recovery files in `quote-backups` share the same disk by default. **Save another copy** lets the owner store a recovery-only file elsewhere. **Restore return file** accepts the encrypted `.qbqlock` file, including older exports. The separate `.qbqdesc` file is for descriptor preservation. New QBQ return records include the optional `owner_path` field. The wallet checks the derived key against the owner before restoring the descriptor. Use 1.3.15 or newer for new QBQ locks and their recovery. Keep the original wallet and descriptor records for earlier exports without a path.

There is no guaranteed return time. Provider failures, network policy changes, higher relay fees, a competing spend by the owner or a reorganization can prevent confirmation. On QBQ keep the original descriptor and key path for a possible withdrawal through Vault after maturity. Verify that no other return is pending before signing another spend. A Bitcoin return uses a fixed fee and can wait for lower fee pressure. Never send a separate payment to unlock an output.

A manually listed lock has no new automatic recovery job. Keep the original descriptor or witness script, outpoint, signing keys and compatible spending software. A seed alone does not describe that output.

## Bitcoin trust model

The production observer uses two public [Esplora API](https://github.com/Blockstream/esplora/blob/master/API.md) services, Blockstream and mempool.space. It checks agreement on chain identity, tip and transaction evidence, reconstructs headers, verifies their proof of work, checks transaction inclusion against the Merkle root, decodes the output and queries whether it was spent. It checks the tip again. A failure or disagreement prevents admission.

The relay does not validate a complete Bitcoin header chain, cumulative work or consensus history. It depends on providers for chain selection, history, height, time and current spend information. Correlated failures or false responses can mislead both. Providers can see transaction and outpoint queries from the relay. Public quotes link keys or commitments, times, prices and outputs. The relay can omit records. The website and Chrome report its observations.

## Read the result

- [GET /v1/market/locked](https://api.qubiqoin.com/v1/market/locked) returns separate readiness flags and recently checked rows. The refresh target is 15 seconds. Evidence ages out after 25 seconds. Each hosted refresh compares live Bitcoin tip hashes from both providers. Only an identical tip can reuse a validated header for up to five minutes and the evidence for a confirmed, still time-locked output on that same chain. A tip change requires fresh output checks. Admission and reservation always repeat the full checks. Provider throttling pauses remote checks and hides unverified rows. A slow observer, high load, provider rate limit, reorganization or outage can hide valid rows. Absence does not prove cancellation.
- `GET /v1/market/locked/{id}` reports recorded, reserved, cancelled or expired through 24 hours after quote expiry. Recorded means a saved listing, even if its evidence is currently stale. A failed lookup leaves the result unknown. A reservation identifies the opposite record.
- A cancellation requires the owner's signature and the relay. It does not need the other owner or an available chain observer. Cancellation cannot remove a lock.
- The [single-writer journal](../../apps/qubiqoin-market/src/collateral/journal.rs) keeps the outpoint unavailable for relisting through maturity, even after cancellation. This is local to this relay. Other services can operate their own books. The journal is not consensus.

## Why automatic settlement remains unavailable

The lock restricts when its original owner can spend. It cannot condition a payment on delivery of a different currency. The scheduled return sends the owner's collateral back to that owner, including after a reservation. No trade executes. The book contains no reciprocal hash lock, verified trade price or obligation to pay a counterparty. A third party asking for a direct payment to complete a reservation can keep that payment.

The [1.3.15 settlement review](settlement-review-1.3.15.md) covers the remaining production limits. The separate [two-chain lab](../swap-v3.md#remaining-risks) documents risks including a secret disclosed by an unconfirmed claim, competing refunds and missed recovery windows. Production settlement needs separate contracts, live observation of both spends, recovery after outages and tested recovery before funds are put at risk. Do not use a quote as proof of payment.
