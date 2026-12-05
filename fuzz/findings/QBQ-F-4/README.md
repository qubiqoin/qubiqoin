# QBQ-F-4: `emission::parse_amount` is lenient (informational)

* Severity: informational. Not reachable: nothing in the workspace calls
  the function (checked with a search of `crates/` and `apps/` at commit
  `c7396616`).
* Where: `crates/qubiqoin-core/src/emission.rs`, `parse_amount`, line 58.
* Input: `input` (the two characters `+1`). Others: `" 1"`, `"1.+5"`,
  `"21000000.00000001"`.
* Found: by reading, while writing the target `amount_parse`, which
  compares it with `qubiqoin_client::amount::parse_qbq` and with the
  definition of the format. Where both accept a text they agree on the
  value (asserted by the target, no violation in the campaign); they
  differ in what they accept.

The function trims white space, lets `u64::from_str` accept a leading `+`
(also inside the padded fraction: `"1.+5"` is 1.05 QBQ) and has no upper
bound at the supply. It is a public function of the consensus crate, so a
future caller would read amounts differently from the wallet and the
wallet daemon.

Regression test: `fuzz_regress_qbq_f_4_parse_amount_is_strict`
(`crates/qubiqoin-core/tests/fuzz_regress_amount.rs`, ignored until the
function is made strict or removed).
