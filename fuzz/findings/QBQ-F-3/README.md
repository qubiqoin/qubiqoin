# QBQ-F-3: `ChunkAssembler` allocates for what one small chunk announces

* Severity: low. Bounded (about 1.5 MB per assembler in `add`, 16 MiB in
  `finish`). Not reachable from the network; reachable by whoever shows a
  QR code or hands a chunk file to an air-gapped signer.
* Where: `crates/qubiqoin-wallet-core/src/transfer.rs`,
  `ChunkAssembler::add` line 251 (`vec![None; c.count as usize]`) and
  `ChunkAssembler::finish` line 291
  (`Vec::with_capacity(total_len as usize)`), at commit `c7396616`.
* Inputs (33 bytes each; the target `wallet_transfer` appends the four
  checksum bytes of the format, a hash anyone can compute, which makes the
  chunks 37 bytes):
  * `input-count`: chunk 0 of 65,535 of a 16 MiB object.
  * `input-total`: chunk 0 of 1 of a 16 MiB object, one byte of data.
* Found: by the stable harness (systematic mutations and random inputs of
  the target `wallet_transfer`).

`add` allocates one `Option<Vec<u8>>` slot (24 bytes) per announced chunk
when it sees the first chunk of an object: 1,572,840 bytes for a 37-byte
chunk. `finish` reserves the announced object length before it notices
that the chunks it holds are one byte long: 16,777,216 bytes. Both numbers
are checked against limits (`count <= 65,535`, `total_len <= 16 MiB`), so
the amounts are bounded; they are not in proportion to what was received.

Reproduce (the allocation is measured by the harness's counting allocator):

```
cd fuzz && QBQ_FUZZ_STRICT=1 cargo test --release -p qbq-fuzz-stable -- wallet_transfer
```

Regression tests: `fuzz_regress_qbq_f_3_one_chunk_announcing_65535_chunks`
and `fuzz_regress_qbq_f_3_one_chunk_announcing_a_16_mib_object`
(`crates/qubiqoin-wallet-core/tests/fuzz_regress_transfer.rs`) keep the
inputs and what the assembler says about them; they pass before and after
a fix, because the allocation is not visible through the API.
