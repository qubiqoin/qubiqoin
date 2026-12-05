# QBQ-F-5: a damaged page number in the database header aborts the node at start

* Severity: low (availability of one node after local file damage; no
  funds, no consensus). Not reachable from the network: it needs a changed
  byte in `chain.redb` on the node's own disk.
* Where: `crates/qubiqoin-store/src/chain.rs`, `Chain::open_params`
  (lines 335 to 345 at commit `c7396616`): the panic boundary added in
  commit `bd7b8ff8`. The allocations are in the engine, redb 2.6.4:
  `tree_store/page_store/file_backend/unix.rs:57` (`vec![0; len]`), called
  from `region.rs:175` (`Allocators::from_bytes`, at open) and from
  `page_manager.rs:895` (`get_page_extended`, at the first commit and when
  the database is dropped).
* Inputs (for the target `store_open`; an input is a list of edits to the
  file image of a six-block devnet database):
  * `input` (46 bytes): one byte of the file, offset 39, `0x00 -> 0xef`:
    the top byte of the region tracker's page number.
    "memory allocation of 2199023255552 bytes failed".
  * `input-commit-slot` (29 bytes): bytes 255 to 318, the second commit
    slot, with the page number of the freed-pages tree root at offset 256.
    "memory allocation of 8796093022208 bytes failed", raised when the
    half-opened database is dropped.
  * `input-commit-slot-2` (110 bytes): the same field, damaged differently;
    raised by the first commit after the open. 1 TiB.
* Found: by libFuzzer, target `store_open`, after 1,726 executions (232
  seconds); three more times in the 15 minutes after the first form was
  masked.

`Chain::open` runs the engine inside `catch_unwind`, so that a file the
engine cannot read ends as `StoreError::ResyncRequired` and the node can
set it aside and synchronize again. The engine takes page numbers from the
file header; the top byte of a page number is a size class (the page is
`2^order` base pages long), and the header's own fields are not covered by
a checksum that is checked before they are used. A damaged size class makes
the engine ask for a buffer of terabytes. The allocation fails, and a
failed allocation is not a panic: the process aborts. The boundary does not
catch it, so the node dies at every start with a message that says nothing
about the database, instead of recovering.

Reproduce on any platform (stable toolchain; the database is opened in a
child process, because the failure is an abort):

```
cargo test -p qubiqoin-store --test fuzz_regress_store -- --ignored fuzz_regress_qbq_f_5_a_damaged
```

In the libFuzzer binary (container):

```
QBQ_FUZZ_STRICT=1 /target/x86_64-unknown-linux-gnu/release/store_open /work/fuzz/findings/QBQ-F-5/input
```

(the target reports the finding instead of opening the file; to see the
abort itself, remove the `ENGINE_HEADER` guard in
`harness/src/targets/store.rs`).

Until this is fixed the target `store_open` does not open a file whose
first 320 bytes (the engine header) were changed: it counts the input as
this finding. Header damage is therefore not explored further; remove the
guard with the fix.

Directions for the owner (not applied): check the geometry and the page
numbers of the header against the file length before the engine opens the
file, or open the database in a way that turns an allocation failure into
an error (a storage backend whose `read` refuses a length beyond the file).
