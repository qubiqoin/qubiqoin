//! Regression test for a finding of the fuzzing of 2026-12-04
//! (`docs/audit/2026-12-04-fuzzing.md`, harness in `fuzz/`).
//!
//! QBQ-F-4 (informational). `emission::parse_amount` is a public parser of
//! decimal amounts that no code in this workspace calls (wallets and the
//! wallet daemon use `qubiqoin_client::amount::parse_qbq`). It accepts text
//! the documented amount format does not: a sign, white space around the
//! number, a sign inside the fraction, and amounts above the supply. If a
//! caller ever appears, two programs would read the same text differently.
//!
//! The test states the strict behaviour. It fails today and is ignored
//! until the function is made strict or removed (then delete this file).

use qubiqoin_core::emission::{COIN, MAX_SUPPLY, parse_amount};

#[test]
fn what_both_parsers_agree_on() {
    assert_eq!(parse_amount("1.5"), Some(150_000_000));
    assert_eq!(parse_amount("0.00000001"), Some(1));
    assert_eq!(parse_amount("21000000"), Some(MAX_SUPPLY));
    assert_eq!(parse_amount("1.000000001"), None);
    assert_eq!(parse_amount(""), None);
    assert_eq!(parse_amount("-1"), None);
}

#[test]
#[ignore = "QBQ-F-4: emission::parse_amount accepts signs, white space and amounts above the supply"]
fn fuzz_regress_qbq_f_4_parse_amount_is_strict() {
    for text in [
        "+1",
        " 1",
        "1 ",
        "\t1.5\n",
        "1.+5",
        "+0.5",
        "21000000.00000001",
        "184467440737",
    ] {
        assert_eq!(
            parse_amount(text),
            None,
            "parse_amount({text:?}) is accepted (as {:?} qubit; one QBQ is {COIN})",
            parse_amount(text)
        );
    }
}
