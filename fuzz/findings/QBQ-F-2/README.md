# QBQ-F-2: `Psqt::from_bytes` allocates for 65,535 inputs before checking the base

* Severity: low. Bounded (at most about 1.4 MB: a base of 1 MiB plus
  5 * 65,535 bytes). Not reachable from the network; reachable by whoever
  hands a PSQT to a wallet.
* Where: `crates/qubiqoin-wallet-core/src/psqt.rs`, `Psqt::from_bytes`,
  lines 529 to 537 at commit `c7396616`.
* Input: `input` (46 bytes): magic, version, a domain, a base of four
  bytes: transaction version 1 and `n_in = 0xffff`.
* Found: by the stable harness (systematic mutation of a PSQT seed: 146,116
  bytes allocated for 263 bytes of input); the 46-byte input is the
  smallest form.

`n_in` is read from bytes 2 and 3 of the base and used for
`Vec::with_capacity(base.len() + 5 * n_in)` and `resize` before anything
has checked that the base can hold that many inputs. The input is then
refused by `Transaction::from_bytes`, as it should be. Measured: 327,679
bytes allocated for the 46-byte input (bound stated by the harness:
96 * len + 64 KiB).

Reproduce (the allocation is measured by the harness's counting allocator):

```
cd fuzz && QBQ_FUZZ_STRICT=1 cargo test --release -p qbq-fuzz-stable -- psqt_decode
```

Regression test:
`fuzz_regress_qbq_f_2_a_base_that_claims_65535_inputs_is_refused`
(`crates/qubiqoin-wallet-core/tests/fuzz_regress_psqt.rs`) keeps the input
and the refusal; it passes before and after a fix, because the allocation
is not visible through the API.
