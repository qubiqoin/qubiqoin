//! Amounts as text: decimal QBQ with up to eight fractional digits, parsed
//! and printed with integers only.
//!
//! 1 QBQ = 100,000,000 qubit. No function here uses floating point: a
//! binary float cannot represent `0.1`, and an amount that is off by one
//! qubit is a wrong amount.

use qubiqoin_core::emission::{COIN, MAX_SUPPLY};

/// Why a text is not an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AmountError {
    #[error("the amount is empty")]
    Empty,
    #[error("an amount is digits with at most one decimal point")]
    Malformed,
    #[error("an amount is not negative")]
    Negative,
    #[error("an amount has at most 8 fractional digits (1 qubit is 0.00000001 QBQ)")]
    TooPrecise,
    #[error("the amount is more than the 21,000,000 QBQ that can ever exist")]
    AboveSupply,
}

/// Parses decimal QBQ into qubit.
///
/// Accepted: one or more ASCII digits, optionally followed by a point and
/// one to eight digits (`"5"`, `"0.1"`, `"12.34567890"`), or a point followed
/// by one to eight digits (`".5"`). Refused: a sign, an exponent (`1e-8`),
/// separators, surrounding space, more than eight fractional digits, and
/// anything above the maximum supply.
pub fn parse_qbq(s: &str) -> Result<u64, AmountError> {
    if s.is_empty() {
        return Err(AmountError::Empty);
    }
    if s.starts_with('-') {
        return Err(AmountError::Negative);
    }
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if !digits(int) || !frac.is_none_or(digits) {
        return Err(AmountError::Malformed);
    }
    match frac {
        Some("") => return Err(AmountError::Malformed),
        None if int.is_empty() => return Err(AmountError::Malformed),
        Some(f) if f.len() > 8 => return Err(AmountError::TooPrecise),
        _ => {}
    }
    // Leading zeros carry no value; what is left of a number within the
    // supply has at most eight digits.
    let int = int.trim_start_matches('0');
    if int.len() > 8 {
        return Err(AmountError::AboveSupply);
    }
    let whole: u64 = if int.is_empty() {
        0
    } else {
        int.parse().map_err(|_| AmountError::Malformed)?
    };
    let mut part: u64 = 0;
    if let Some(f) = frac {
        let value: u64 = f.parse().map_err(|_| AmountError::Malformed)?;
        let scale = 10u64.pow(8 - f.len() as u32);
        part = value * scale;
    }
    let qubit = whole
        .checked_mul(COIN)
        .and_then(|v| v.checked_add(part))
        .ok_or(AmountError::AboveSupply)?;
    if qubit > MAX_SUPPLY {
        return Err(AmountError::AboveSupply);
    }
    Ok(qubit)
}

/// Prints qubit as decimal QBQ with exactly eight fractional digits, as
/// Bitcoin Core prints amounts.
pub fn format_qbq(qubit: u64) -> String {
    format!("{}.{:08}", qubit / COIN, qubit % COIN)
}

/// Prints a signed amount (a debit is negative) with exactly eight
/// fractional digits.
pub fn format_qbq_signed(qubit: i128) -> String {
    let sign = if qubit < 0 { "-" } else { "" };
    let abs = qubit.unsigned_abs();
    let coin = u128::from(COIN);
    format!("{sign}{}.{:08}", abs / coin, abs % coin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_amounts() {
        assert_eq!(parse_qbq("0"), Ok(0));
        assert_eq!(parse_qbq("1"), Ok(COIN));
        assert_eq!(parse_qbq("0.1"), Ok(10_000_000));
        assert_eq!(parse_qbq(".5"), Ok(50_000_000));
        assert_eq!(parse_qbq("12.34567890"), Ok(1_234_567_890));
        assert_eq!(parse_qbq("000.10000000"), Ok(10_000_000));
        assert_eq!(parse_qbq("21000000"), Ok(MAX_SUPPLY));
        assert_eq!(parse_qbq("21000000.00000000"), Ok(MAX_SUPPLY));
    }

    #[test]
    fn one_qubit_round_trips_exactly() {
        assert_eq!(parse_qbq("0.00000001"), Ok(1));
        assert_eq!(format_qbq(1), "0.00000001");
        assert_eq!(parse_qbq(&format_qbq(1)), Ok(1));
        for q in [
            0,
            1,
            9,
            10,
            99_999_999,
            COIN,
            COIN + 1,
            MAX_SUPPLY - 1,
            MAX_SUPPLY,
        ] {
            assert_eq!(parse_qbq(&format_qbq(q)), Ok(q), "{q}");
        }
    }

    #[test]
    fn what_is_refused() {
        assert_eq!(parse_qbq(""), Err(AmountError::Empty));
        assert_eq!(parse_qbq("1e-8"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("1E8"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("0.123456789"), Err(AmountError::TooPrecise));
        assert_eq!(parse_qbq("0.000000001"), Err(AmountError::TooPrecise));
        assert_eq!(parse_qbq("-1"), Err(AmountError::Negative));
        assert_eq!(parse_qbq("-0.1"), Err(AmountError::Negative));
        assert_eq!(parse_qbq("+1"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("1."), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("."), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("1.2.3"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("1,5"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq(" 1"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("1 "), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("1_000"), Err(AmountError::Malformed));
        assert_eq!(parse_qbq("0x10"), Err(AmountError::Malformed));
        // A digit that is not an ASCII digit.
        assert_eq!(parse_qbq("\u{0661}"), Err(AmountError::Malformed));
        assert_eq!(
            parse_qbq("21000000.00000001"),
            Err(AmountError::AboveSupply)
        );
        assert_eq!(parse_qbq("21000001"), Err(AmountError::AboveSupply));
        assert_eq!(
            parse_qbq("99999999999999999999999"),
            Err(AmountError::AboveSupply)
        );
    }

    #[test]
    fn printing() {
        assert_eq!(format_qbq(0), "0.00000000");
        assert_eq!(format_qbq(10_000_000), "0.10000000");
        assert_eq!(format_qbq(MAX_SUPPLY), "21000000.00000000");
        assert_eq!(format_qbq_signed(-1), "-0.00000001");
        assert_eq!(format_qbq_signed(-150_000_000), "-1.50000000");
        assert_eq!(format_qbq_signed(150_000_000), "1.50000000");
        assert_eq!(format_qbq_signed(0), "0.00000000");
    }
}
