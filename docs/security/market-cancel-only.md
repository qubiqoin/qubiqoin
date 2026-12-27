# Mainnet Exchanger security review · Cancellation only

**Scope.** This internal source review covers the QBQ/BTC v1 archive, its relay and the cancellation paths in Windows and Chrome. It describes the 1.3.11 design. It does not certify deployed services, installed binaries, other relays, endpoint integrity or the safety of live swaps. The [1.3.10 review](market-review-1.3.10.md) describes the earlier request system.

## Security decision

The old wallet budget could reduce accidental overcommitment on one device. Independent clients, concurrent sessions, ordinary payments and incomplete relay data made that estimate unsuitable as proof of collateral. A signed request contains no enforceable claim on a chain output.

**The public relay rejects every publication, match and maker check-in.** No wallet preference, request header, command-line option or environment variable can enable those actions in this implementation. Even an exact replay of an earlier publication or match is denied. The only accepted write is a verified participant cancellation of a retained, unexpired legacy request.

## Enforcement boundaries

| Component | Required behavior |
| --- | --- |
| [HTTP handler](../../apps/qubiqoin-market/src/main.rs) | Apply body and rate limits. Reject non-cancellation messages before expensive verification. Derive the participant identity from the verified signed message. Client labels and network location grant no signing authority. |
| [Journal](../../apps/qubiqoin-market/src/book.rs) | Check the action again under the book lock before acknowledging any replay. Require the original ID, side, amounts and expiry. Permit the maker or the recorded taker. Persist the transition atomically before updating memory. Reconstruct historical matches only when validating stored records. |
| [Desktop](../../apps/qubiqoin-wallet/src/market.rs) | Check the original proof and participant before review. Confirm the wallet password and bind approval to the current unlock session. Keep the signed cancellation in native memory. The webview receives a temporary ticket bound to the exact action. Verify the receipt against both IDs. |
| [Chrome](../../integrations/chrome/engine/src/lib.rs) | Verify the original signed terms and participant in the wallet engine. Restrict the market signer to cancellation. The website has no authority to sign on behalf of either wallet. |
| [Feed validation](../../apps/qubiqoin-wallet/src/market/snapshot.rs) | Require Mainnet v1, QBQ/BTC, `mode: cancel_only`, settlement disabled, null price and empty trading lists. Separate open and matched legacy records from cancelled and expired activity. Reject duplicate IDs and live presence claims. |

A node or terminal can read public records. Direct calls to the same relay encounter the same server checks. A person who controls a signing key can create messages elsewhere, but those messages cannot open a listing here. An ordinary transaction remains governed by its own network. The [Bitcoin payment path](../../apps/qubiqoin-wallet/src/bitcoin.rs) checks the reviewed source, unlock session and inputs separately. No archive action spends, freezes or refunds money.

## Recovery and operational limits

- Only an identical recorded cancellation can receive the prior acknowledgment after its initial freshness window. The original proof remains public until its original expiry plus 24 hours. Wallet retries may expire sooner.
- The lock serializes one process. Operate one writer per journal. Protect the journal and backups against unauthorized writes and rollback. Keep the service on loopback behind the intended proxy. Never roll back to a binary that accepts publications.
- Missing or suppressed records, provider outages, clock differences and compromised devices remain risks. Proof verification cannot prove completeness. Public metadata may be copied permanently. A market ID has no inherent link to a spendable balance.
- Keep settlement closed. A future funded design needs independent validation of both deposits, exclusive reservations across devices, reorganization-aware spend tracking, safe handling of competing claims, fee recovery, unattended recovery and external review. The [test-network risks](../swap-v3.md#remaining-risks) include loss of the entire payment.

## Targeted offline checks

Use cached dependencies and disposable test state from the repository root. These commands exercise local rules. They do not assess production traffic or move funds.

```sh
cargo test --offline --locked -p qubiqoin-market
cargo test --offline --locked -p qubiqoin-wallet-core --lib market::tests
cargo test --offline --locked -p qubiqoin-wallet --lib market::
cargo test --offline --locked -p qubiqoin-wallet --lib bitcoin::tests::review_commits_to_inputs_recipient_change_and_fee -- --exact
```

Check for denial of signed publications, matches and check-ins, unchanged files on rejection, participant-only cancellation, exact retries after restart and archive expiry. See the [operator guide](../../deploy/market/README.md) for rollout and retention.
