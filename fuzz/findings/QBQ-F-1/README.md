# QBQ-F-1: `Psqt::from_bytes` accepts bytes after the base transaction

* Severity: low. Not reachable from the network; reachable by whoever hands
  a PSQT to a signer or a combiner (file, QR code, Base64 text).
* Where: `crates/qubiqoin-wallet-core/src/psqt.rs`, `Psqt::from_bytes`,
  lines 526 to 539 at commit `c7396616`.
* Input: `input` (265 bytes): the unsigned single-owner PSQT made from
  `docs/spec/vectors/core-tx.json`, with the base length raised by one and
  the byte `0x01` inserted after the last output of the base.
* Found: by reading the decoder while writing the round-trip property;
  confirmed by a directed test, then by both harnesses once the input was a
  seed (`seeds/psqt_decode/000-QBQ-F-1-byte-after-the-base`).

The decoder appends five zero bytes per input to the base and gives the
result to `Transaction::from_bytes`. The extra byte is read as the start of
the first witness (`policy_len = 1`, the policy is the first zero byte, then
branch 0, no preimage, no authorization). The transaction decodes, the
witnesses are dropped, and the PSQT that comes back encodes to 264 bytes.
Up to 4,536 arbitrary bytes per PSQT can ride along this way.

Reproduce:

```
cargo test -p qubiqoin-wallet-core --test fuzz_regress_psqt -- --ignored
cd fuzz && QBQ_FUZZ_STRICT=1 cargo test --release -p qbq-fuzz-stable -- psqt_decode
```

Regression test: `fuzz_regress_qbq_f_1_bytes_after_the_base_are_refused`
(`crates/qubiqoin-wallet-core/tests/fuzz_regress_psqt.rs`, ignored until
fixed).
