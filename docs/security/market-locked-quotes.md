# What a locked QBQ / BTC quote proves

**Scope as of 1.3.17.** This engineering note describes the Windows wallet and relay checks. No independent audit has been completed. An open quote means the relay recently observed one qualifying owner-controlled output. The original owner retains spending authority at maturity. The other party receives no enforceable right to the funds.

## Mainnet deposit restriction

The [native Windows handler](../../apps/qubiqoin-wallet/src/market/funding.rs) rejects new market reviews and deposits before opening the wallet store. An old interface, a still-valid approval, a relay readiness flag or a wallet setting cannot enable funding. Only a unit test with a simulated chain and relay can exercise the old funding flow. This wallet restriction leaves ordinary transfers and the consensus rules unchanged. It does not control older installations or other software.

- **Calculator** and **Find quotes** inspect the terms on **Asks** and **Bids**. The Mainnet interface offers no new reservations. A reservation in the relay protocol closes two records without paying either party.
- The status response at `/api/market/funding` reports `new_deposits: false`. The handler accepts status, discard, backup export, restore, stop auto-listing and return rechecks. Windows 1.3.17 adds `recover_local` to check the selected wallet’s own backup directory. The separate Vault lookup uses the public QBQ recovery list.
- An earlier Bitcoin funding transaction may have reached a provider even if the wallet received no reply. The watcher checks the original ID without rebroadcasting the parent. It preserves input reservations for an unresolved signed parent before maturity and can still submit the owner's signed return.
- Existing listings and cancellation use the [separate quote handler](../../apps/qubiqoin-wallet/src/market/locked.rs). A watch job with prior approval can still list its funded output after verification. None of these operations changes the output’s spending conditions.

## From wallet to book

The diagram includes the reservation messages that earlier clients could submit to the relay.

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

These terms describe existing deposits made with the Windows 1.3.15 wallet. An older or manually created lock may have different terms. Read its actual script and return file.

| Property | Existing QBQ ask | Existing Bitcoin bid |
| --- | --- | --- |
| Input source | Spendable confirmed coins on a synchronized local Full DNA | Up to eight confirmed built-in Bitcoin outputs, excluding locally reserved inputs |
| Owner | One receive key belonging to the selected wallet | Built-in compressed Bitcoin public key |
| Output | Single-key policy with an absolute timestamp | Native P2WSH with an absolute timestamp, CHECKLOCKTIMEVERIFY, DROP and the owner's signature check |
| Threshold | Review time plus 50 days | Review time plus the requested quote lifetime plus 24 hours |
| Return | A signed sweep to the same owner's single-key address | A signed spend to the same owner's built-in P2WPKH address |

The [QBQ planner](../../apps/qubiqoin-wallet/src/plans/collateral.rs) in 1.3.15 checked that the deposit could cover the return fee and leave a usable output. The wallet encrypted the descriptor and owner key path in a separate `.qbqdesc` file and verified the signed return against the proposed output at its future median time. Before submitting it later, the wallet must still check the actual unspent output and the current chain rules.

The [Bitcoin planner](../../apps/qubiqoin-wallet/src/bitcoin/collateral.rs) in 1.3.15 used two satoshis per virtual byte with conservative size estimates. The return spends output zero and pays a fixed fee of 0.00000226 BTC. Both fees together must fit within one quarter of the lock amount. The Bitcoin spending condition is an absolute lock. Timestamp finality requires the median of the prior 11 blocks to be strictly greater than the transaction's lock time. [BIP 65](https://github.com/bitcoin/bips/blob/master/bip-0065.mediawiki) and [BIP 113](https://github.com/bitcoin/bips/blob/master/bip-0113.mediawiki).

### What survives a restart

1. In 1.3.15, a user could approve one exact deposit after reviewing the debit, both fees and the earliest return. Windows 1.3.17 cannot act on an earlier approval to fund a new deposit.
2. Version 1.3.15 saved an encrypted return at `quote-backups/<wallet-id>/QBQ-<deposit-id>.qbqlock` under the network data directory. It checked the file before submission. A backup lacks funding authorization and permission to publish. A saved file can outlive a failed submission. Check the original deposit ID.
3. After six confirmations, the active unlocked wallet can try to list the exact output within the initial 24-hour window. The seller's extra day allows time to retain the 49 days required at admission. The listing uses the requested lifetime from the time the wallet prepares the listing. An unsuccessful listing cannot reverse a deposit.
4. The wallet checks for maturity independently of any quote, reservation or cancellation. It needs to be open, unlocked, connected and on the correct wallet. The QBQ return needs synchronized Full DNA. Bitcoin uses Blockstream. When both the local clock and the relevant chain permit, the wallet can submit the signed return. Submission alone does not establish confirmation.
5. Windows 1.3.17 automatically checks for missing return records while the original wallet is selected and unlocked. **Find my returns** runs a local check on demand. If moving to a new computer, restore and sync the original wallet, then use **Advanced · Import a backup → Restore return file** for a separate encrypted `.qbqlock` copy. Compare the deposit and return IDs with your records.

### What the local search checks

The [Windows recovery code](../../apps/qubiqoin-wallet/src/market/funding/recovery.rs) looks only in the selected wallet’s `quote-backups` directory for the expected filenames. It limits file sizes and the number of records scanned. It rejects symlinks and Windows reparse points. The wallet authenticates the encrypted contents and checks the wallet ID and deposit ID. Before restoring tracking, it checks the owner, spending conditions, destination and signed return. A recovered job cannot initiate a new deposit or publish a quote. The search does not establish whether the deposit was confirmed.

The live records in `quote-returns` and the recovery files in `quote-backups` share the same disk by default. **Save another copy** exports an encrypted return for separate storage. The separate `.qbqdesc` file preserves the QBQ descriptor. It cannot substitute for a signed return. QBQ return records from 1.3.15 include the optional `owner_path` field. The wallet checks the derived key against the owner before restoring the descriptor. Keep the original wallet and descriptor records for earlier exports without a path.

### QBQ recovery hints

The [relay](../../apps/qubiqoin-market/src/collateral/journal.rs) serves `GET /v1/market/locked/recovery` without wallet-specific parameters. Its response contains `network`, `version`, `time` and up to 128 `outputs`. Each output has only `txid`, `vout` and `unlock`. It includes previously listed QBQ asks, even if cancelled, expired or reserved, through 24 hours after each output’s unlock time. The ordinary status endpoint stops displaying full terms 24 hours after listing expiry. This lookup leaves that deadline and journal retention unchanged. Public output references can still be linked to earlier listings and blockchain records.

**Find my returns** retrieves the same list for everyone. It sends no wallet ID, balance, address, key, chosen output or locally matched result to the relay. As with any network request, the relay can observe the caller’s IP address and request time. The list gives no evidence of current ownership, value, confirmation depth or spending status.

The [Windows wallet](../../apps/qubiqoin-wallet/src/market/locked/recovery.rs) checks each candidate against synchronized Full DNA. It looks for an unspent, non-reward QBQ payment with at least six confirmations and an exact match to the timestamp policy of a local receive key. It excludes pending spends and tracked returns. The wallet rechecks the selected output before saving a missing descriptor in [Vault](../public-market.md#if-no-signed-return-is-available). Restoring the descriptor creates no signed return. The owner must review a withdrawal separately after maturity. This path cannot recover Bitcoin.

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
