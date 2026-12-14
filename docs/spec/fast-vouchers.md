# Fixed-price vouchers and forwarding between two channels

These experiments measure how quickly a merchant can check, record and act on a payment right when the payer has already signed the transaction. They run only in [the wallet's Rust tests](../../apps/qubiqoin-wallet/src/channel.rs) on an in-memory devnet, with public TEST seeds and real wallet signatures. Each pair of endpoints runs on the same computer. There is no public listener, wallet setting or mainnet activation.

**Acceptance gives the merchant a conditional right to settle.** A merchant with a second funded channel can make an onward payment immediately. The first channel's proceeds become spendable on-chain only when the settlement pays them. The final recipient starts with zero spendable balance and the tests check that this remains zero through checkout.

## What the two wallets agree on

The payer and merchant each generate a different key. Both import and check the same policy and monitor one specific deposit outpoint. Either they spend it together, or the payer may spend it alone starting at the agreed refund height. Checkout requires at least two confirmations.

**The 1 QBQ in the first test is a deposit.** The payer chooses the capacity. The second test uses 0.10 QBQ per channel. Unused value goes back to the payer after the settlement fee. The protocol charges no fee per voucher. Funding and closing the channels use ordinary transactions that pay network fees.

The test uses a fixed price of 0.05 QBQ per sale. Before checkout, the payer signs eight alternative settlements. State number `n` pays the merchant `n × 0.05 QBQ` and returns the rest, less the fee, to the payer. There is one transaction input and there are two outputs. Every state spends the **same** deposit. Only one of them can confirm. The wallet planner applies its dust, fee and size checks to each state. The test caps a batch at 16 states.

The payer keeps these partially signed transactions (PSQTs) private. Sending the entire batch would hand the merchant the right to claim the largest amount immediately. The test keeps the wire buffers in memory and zeroes them on drop. It does not implement secure device storage or make guarantees about temporary copies.

## Checkout and recovery

1. Both wallets independently check their chain view, the unspent deposit, its amount, height, policy and the remaining refund window. The test also checks for a conflicting spend visible in the local test mempool.
2. The payer releases only the next PSQT. A retry uses the same signed bytes. No new signature is needed at checkout. The test binds an ephemeral port on `127.0.0.1`, checks the peer address and port against its own connecting socket and closes the listener before sending data. A four-byte big-endian length prefixes each encrypted frame.
3. The merchant bounds the wire message to less than 40 KiB, decodes it and requires precisely the next cumulative amount. It independently reconstructs the transaction, fee and signing request. It checks the network domain, outpoint, funding metadata, policy, branch, both outputs and a single payer authorization covering all inputs and outputs. Both the ML-DSA and SLH-DSA signatures must verify.
4. The merchant stages the new state, then encrypts the latest PSQT using the wallet's XChaCha20-Poly1305 container. The wallet writes an owner-only temporary file, flushes it with `sync_all` and renames it over the previous checkpoint. Only after that succeeds does the merchant replace its in-memory state, credit one increment and acknowledge the SHA-256 digest of this specific encrypted request. The sender checks the authenticated response and digest before advancing.
5. The test rejects replayed, skipped, damaged, oversized and truncated messages. An injected storage failure leaves the merchant's balance unchanged. No checkout submits a transaction.
6. The test drops the merchant wallet and encryption key, recreates the wallet from its TEST seed, imports the original descriptor, rescans and decrypts the checkpoint with the temporary password. The merchant verifies the receipt against a separately trusted sale number. Recovery grants no additional credit. An older valid receipt and a modified encrypted checkpoint both fail.

The restart is simulated within one process. The password is randomly generated for this run and kept in memory. The test deletes the temporary directory on exit. A real system would also need recoverable secrets, atomic storage of the receipt together with the order ledger, a monotonic reference protected against rollback, serialized acceptance per deposit and a binding to the customer and purchase. Rolling back both the ledger and the receipt defeats this check. Power-loss durability depends on the filesystem and platform. This test does not simulate a hard power cut.

## Lost acknowledgements

The test harness provisions both ends of each TCP connection with a random shared secret. Each request and response uses XChaCha20-Poly1305, a fresh 24-byte nonce, and separate request and response context strings. A new attempt has a different encrypted request digest even when the voucher is identical. The harness checks the response against the outstanding request. This assumes a trusted setup. A public deployment would need independent peer identification, key exchange and replay protection across devices.

The test drops the first response after the merchant writes the receipt. The payer hits a 150 ms socket timeout and keeps that voucher pending. It cannot advance to the next sale. The merchant reloads the checkpoint. Two further attempts inject a damaged authentication tag and an authenticated response for a different request. Neither advances the payer. On a successful retry, the merchant recognizes the exact latest signed voucher, verifies the channel is still usable and rewrites the checkpoint before acknowledging it. The additional credit is zero.

A timeout leaves the payment unresolved. The merchant may already hold a valid claim. The test keeps the sender's reservation in memory, so it covers reconnection while the sender process survives. A deployed wallet would have to persist the reservation before sending, recover it after a crash and reconcile it against the merchant or the eventual channel close.

## Forwarding before settlement

In the second experiment A funds a channel to B and B funds a separate channel to C. Both deposits confirm before sales begin. Each payer prepares six cumulative states in 0.01 QBQ increments. Once B verifies a sale from A, B can immediately issue the corresponding state to C. The test rejects forwarding before a receipt arrives, forwarding twice for one sale and advancing beyond the cumulative amount B has received.

After six sales C holds a 0.06 QBQ claim against B's deposit and B holds a 0.06 QBQ claim against A's deposit. All six sales occur at the same block height with an empty mempool. The test drops both payer wallets and their prepared vouchers. C alone closes B's channel, confirms the settlement and spends the exact new output while A's deposit remains untouched. B then recovers the inbound receipt without A, closes that channel and spends the exact proceeds too.

This requires B's own outgoing liquidity. The two payments are independent. A relies on B to forward, B bears losses if its incoming claim fails, and C must still watch its own channel and settle in time. There is no atomic exchange across the two channels, no general routing or replenishment, and no protection from forwarding the same incoming value through another uncontrolled instance. The test exercises one serial route.

### What the six sales cost

This Devnet experiment uses a fixed rate of 1,000 qubits per 1,000 transaction bytes. The [adaptive fee schedule](mempool-policy.md) for ordinary payments leaves the relay rate for custom channel spends unchanged. The test reads fees from wallet plans and checks the confirmed beneficiary and change outputs. A and B each lock 0.10 QBQ. From each deposit, the recipient gets 0.06 QBQ, settlement costs 0.00074397 QBQ and the payer gets 0.03925603 QBQ back. Each opening transaction costs another 0.00037244 QBQ outside the deposit.

| Network fees | One channel | Both channels |
| --- | ---: | ---: |
| Funding | 37,244 qubit | 74,488 qubit |
| Six off-chain updates per channel | 0 | 0 |
| Settlement | 74,397 qubit | 148,794 qubit |
| Total | 111,641 qubit | 223,282 qubit |
| Average per sale, rounded | 0.00018607 QBQ | 0.00037214 QBQ |

The four network transactions together cost 0.00223282 QBQ. The average divides that by six completed sales. It is an accounting estimate, independent of the test's message retry count. An individual sale carries no additional protocol fee. In this example B covers the second channel's costs and charges no forwarding fee. Fee rates, input counts, channel utilization and a refund instead of a settlement can change the result. Each subsequent proof-of-spend transaction costs another 37,203 qubit and is excluded from the channel totals.

## Settlement and risk

The test stops new checkouts when the next block height plus four reaches the refund height. Those four blocks are reserved for settlement. The merchant can still recover a saved state during the reserve. The test refuses to initiate settlement once the payer's refund branch is available. A separate test follows the payer-only timeout path.

After six sales the payer goes away with two unreleased states. The merchant recovers the 0.30 QBQ claim, adds its own signature, validates and submits the settlement without further help from the payer. The test mines it under existing consensus rules, then spends exactly the merchant's new output in another confirmed transaction and checks the recipient's output after fees.

The reserve is an illustrative choice. Neither inclusion before the refund height nor protection against chain reorganizations is guaranteed. A fee increase, downtime, a lost receipt, a competing refund, disclosure of a future state or a previously signed settlement can cause losses. A pre-signed voucher cannot revoke earlier states. This mechanism is one-way and tied to one merchant and deposit.

## Measured on Windows

One optimized Windows 1.2.8 run on 14 December 2026 used real TCP loopback connections, encrypted frames, encrypted storage and authenticated acknowledgements. The figures describe this test machine. They do not predict Internet performance.

| Operation | Observed time |
| --- | ---: |
| Prepare eight payer signatures | 17.639 s |
| Verify one received voucher and stage the update | 2.553–3.456 ms |
| Direct TCP checkout through encrypted save and acknowledgement, median of six | 6.934 ms |
| Slowest direct checkout | 9.464 ms |
| Merchant signing and submission to the local node | 2.012 s |
| Prepare two channels with six vouchers each, including file key setup | 26.245 s |
| Two sequential checkouts A → B → C, median of five ordinary sales | 12.946 ms |
| Slowest ordinary two-hop sale | 13.889 ms |

Each PSQT occupied 37,419 bytes. Signing during checkout in the companion test took 2.192–2.444 seconds including local verification. Pre-signing moves that work ahead of the sale. No subsecond transfer of spendable on-chain funds was measured.

The first forwarded sale deliberately lost a response. The sender timed out after 162.635 ms. The successful retry took 3.340 ms after the recovery and two injected invalid replies. This exceptional sale is excluded from the ordinary latency figures. The five remaining sales took 12.910, 13.889, 13.609, 12.946 and 12.684 ms in sequence across both hops. A separate release run under concurrent build load measured a 17.817 ms median and 21.252 ms worst time across both hops.

## Reproduction

From the repository root run

```sh
cargo test --release --locked -p qubiqoin-wallet --lib channel:: -- --nocapture
```

The test prints preparation time, message size, each recipient check, round trips and the merchant's final signing and local submission. Recipient timing includes binary decoding, chain and policy checks, transaction reconstruction, signature verification and staging the update. Round-trip timing starts before the payer's checks and includes sending the voucher over TCP, recipient verification, encrypted file replacement and receiving and checking the response.

Connection setup and initial key derivation with Argon2id occur before checkout. The timings exclude Internet latency, wallet recovery, preparation, settlement, mining and confirmations. The test asserts correctness without imposing a hardware-specific time limit.
