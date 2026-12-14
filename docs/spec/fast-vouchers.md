# Fixed-price vouchers on a one-way channel

This experiment measures how quickly a merchant can check and record a payment right when the payer has already signed the transaction. It runs only in [the wallet's Rust tests](../../apps/qubiqoin-wallet/src/channel.rs) on an in-memory devnet, with public TEST seeds and real wallet signatures. Two endpoints run on the same computer. There is no public listener, wallet setting or mainnet activation.

**Acceptance gives the merchant a conditional right to settle.** The merchant cannot spend the proceeds until a settlement actually pays them. The test checks that the merchant has zero spendable balance after each checkout.

## What the two wallets agree on

The payer and merchant each generate a different key. Both import and check the same policy and monitor one specific deposit outpoint. Either they spend it together, or the payer may spend it alone starting at the agreed refund height. The test deposit is 1 QBQ. Checkout requires at least two confirmations.

The test uses a fixed price of 0.05 QBQ per sale. Before checkout, the payer signs eight alternative settlements. State number `n` pays the merchant `n × 0.05 QBQ` and returns the rest, less the fee, to the payer. There is one transaction input and there are two outputs. Every state spends the **same** deposit. Only one of them can confirm. The wallet planner applies its dust, fee and size checks to each state. The test caps a batch at 16 states.

The payer keeps these partially signed transactions (PSQTs) private. Sending the entire batch would hand the merchant the right to claim the largest amount immediately. The test keeps the wire buffers in memory and zeroes them on drop. It does not implement secure device storage or make guarantees about temporary copies.

## Checkout and recovery

1. Both wallets independently check their chain view, the unspent deposit, its amount, height, policy and the remaining refund window. The test also checks for a conflicting spend visible in the local test mempool.
2. The payer releases only the next PSQT. A retry before acknowledgement returns identical bytes. No new signature is needed at checkout. The payer sends a four-byte big-endian length followed by the binary PSQT over a single TCP connection. The test binds an ephemeral port on `127.0.0.1`, checks the peer address and port against its own connecting socket and closes the listener before sending data.
3. The merchant bounds the wire message to less than 40 KiB, decodes it and requires precisely the next cumulative amount. It independently reconstructs the transaction, fee and signing request. It checks the network domain, outpoint, funding metadata, policy, branch, both outputs and a single payer authorization covering all inputs and outputs. Both the ML-DSA and SLH-DSA signatures must verify.
4. The merchant stages the new state, then encrypts the latest PSQT using the wallet's XChaCha20-Poly1305 container. The wallet writes an owner-only temporary file, flushes it with `sync_all` and renames it over the previous checkpoint. Only after that succeeds does the merchant replace its in-memory state, credit one increment and return the SHA-256 digest of the accepted PSQT. The sender checks this digest before advancing. This associates the response with the submitted bytes on the test socket. It provides no independent proof of the respondent's identity.
5. The test rejects replayed, skipped, damaged, oversized and truncated messages. An injected storage failure leaves the merchant's balance unchanged. No checkout submits a transaction.
6. The test drops the merchant wallet and encryption key, recreates the wallet from its TEST seed, imports the original descriptor, rescans and decrypts the checkpoint with the temporary password. The merchant verifies the receipt against a separately trusted sale number. Recovery grants no additional credit. An older valid receipt and a modified encrypted checkpoint both fail.

The restart is simulated within one process. The password is randomly generated for this run and kept in memory. The test deletes the temporary directory on exit. A real system would also need recoverable secrets, atomic storage of the receipt together with the order ledger, a monotonic reference protected against rollback, serialized acceptance per deposit, a binding to the customer and purchase, and authenticated, idempotent acknowledgements. Rolling back both the ledger and the receipt defeats this check. Power-loss durability depends on the filesystem and platform. This test does not simulate a hard power cut.

## Settlement and risk

The test stops new checkouts when the next block height plus four reaches the refund height. Those four blocks are reserved for settlement. The merchant can still recover a saved state during the reserve. The test refuses to initiate settlement once the payer's refund branch is available. A separate test follows the payer-only timeout path.

After six sales the payer goes away with two unreleased states. The merchant recovers the 0.30 QBQ claim, adds its own signature, validates and submits the settlement without further help from the payer. The test mines it under existing consensus rules, then spends exactly the merchant's new output in another confirmed transaction and checks the recipient's output after fees.

The reserve is an illustrative choice. Neither inclusion before the refund height nor protection against chain reorganizations is guaranteed. A fee increase, downtime, a lost receipt, a competing refund, disclosure of a future state or a previously signed settlement can cause losses. A pre-signed voucher cannot revoke earlier states. This mechanism is one-way and tied to one merchant and deposit.

## Measured on Windows

One optimized 1.2.7 test run on 14 December 2026 produced these results for six successive checkouts on one computer.

| Operation | Observed time |
| --- | ---: |
| Prepare eight payer signatures | 19.734 s |
| Verify one received voucher and stage the update | 2.387–4.515 ms |
| TCP checkout through encrypted save and acknowledgement, median | 6.849 ms |
| Slowest of the six TCP checkouts | 9.304 ms |
| Merchant signing and submission to the local node | 2.416 s |

Each PSQT occupied 37,419 bytes. The six round trips took 6.439, 5.500, 5.296, 9.304, 7.795 and 7.260 ms in order. Signing a fresh payer update during checkout in the companion test took 2.588–2.681 seconds including local verification. Pre-signing moves that work ahead of the sale. No subsecond transfer of spendable on-chain funds was measured.

## Reproduction

From the repository root run

```sh
cargo test --release --locked -p qubiqoin-wallet --lib channel:: -- --nocapture
```

The test prints preparation time, message size, each recipient check, round trips and the merchant's final signing and local submission. Recipient timing includes binary decoding, chain and policy checks, transaction reconstruction, signature verification and staging the update. Round-trip timing starts before the payer's checks and includes sending the voucher over TCP, recipient verification, encrypted file replacement and receiving and checking the response.

Connection setup and initial key derivation with Argon2id occur before checkout. The timings exclude Internet latency, wallet recovery, preparation, settlement, mining and confirmations. The test asserts correctness without imposing a hardware-specific time limit.
