//! Amounts as the wallet shows and reads them.
//!
//! An amount is always an integer number of qubit (1 QBQ = 100,000,000
//! qubit). Nothing here uses floating point: a typed amount is parsed digit
//! by digit, and an amount that cannot be represented exactly is refused.

pub const QUBIT_PER_QBQ: u64 = 100_000_000;

/// `1,234.50` for 123,450,000,000 qubit: thousands separated by commas, at
/// least two decimals, never more than eight, trailing zeros beyond the
/// second decimal dropped.
pub fn display(qubit: u64) -> String {
    let whole = qubit / QUBIT_PER_QBQ;
    let frac = qubit % QUBIT_PER_QBQ;
    let digits = whole.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 10);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let mut f = format!("{frac:08}");
    while f.len() > 2 && f.ends_with('0') {
        f.pop();
    }
    out.push('.');
    out.push_str(&f);
    out
}

/// `display` followed by the ticker.
pub fn with_unit(qubit: u64) -> String {
    format!("{} QBQ", display(qubit))
}

/// Why a typed amount was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmountError {
    Empty,
    /// Something other than digits, one decimal point and thousands commas.
    NotANumber,
    /// More than eight decimals: smaller than one qubit.
    TooPrecise,
    /// Beyond the supply cap.
    TooLarge,
    Zero,
}

impl core::fmt::Display for AmountError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Empty => "Enter an amount.",
            Self::NotANumber => "An amount is digits with an optional decimal point, such as 12.5.",
            Self::TooPrecise => "An amount has at most 8 decimals (one qubit is 0.00000001 QBQ).",
            Self::TooLarge => "That is more than the 21,000,000 QBQ that can ever exist.",
            Self::Zero => "The amount must be more than zero.",
        })
    }
}

/// Parses an amount typed by a person, in QBQ, into qubit.
///
/// Accepted: digits, one `.` as the decimal point, `,` between groups of the
/// whole part (as [`display`] writes it), surrounding white space. Refused:
/// signs, exponents, a second decimal point, more than eight decimals, and
/// anything above the supply cap.
pub fn parse(text: &str) -> Result<u64, AmountError> {
    let t = text.trim();
    if t.is_empty() {
        return Err(AmountError::Empty);
    }
    let (whole, frac) = match t.split_once('.') {
        Some((w, f)) => (w, f),
        None => (t, ""),
    };
    if frac.contains(',') || frac.contains('.') {
        return Err(AmountError::NotANumber);
    }
    let whole: String = whole.chars().filter(|c| *c != ',').collect();
    if whole.is_empty() && frac.is_empty() {
        return Err(AmountError::NotANumber);
    }
    if !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AmountError::NotANumber);
    }
    if frac.len() > 8 {
        return Err(AmountError::TooPrecise);
    }
    let whole_q = if whole.is_empty() {
        0u64
    } else {
        whole
            .parse::<u64>()
            .ok()
            .and_then(|w| w.checked_mul(QUBIT_PER_QBQ))
            .ok_or(AmountError::TooLarge)?
    };
    let mut f = frac.to_string();
    while f.len() < 8 {
        f.push('0');
    }
    let frac_q: u64 = f.parse().map_err(|_| AmountError::NotANumber)?;
    let total = whole_q.checked_add(frac_q).ok_or(AmountError::TooLarge)?;
    if total > qubiqoin_core::emission::MAX_SUPPLY {
        return Err(AmountError::TooLarge);
    }
    if total == 0 {
        return Err(AmountError::Zero);
    }
    Ok(total)
}

/// A hashrate in words: `1.25 MH/s`.
pub fn hashrate(hs: f64) -> String {
    if !hs.is_finite() || hs <= 0.0 {
        return "0 H/s".into();
    }
    let units = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s"];
    let mut v = hs;
    let mut i = 0;
    while v >= 1000.0 && i + 1 < units.len() {
        v /= 1000.0;
        i += 1;
    }
    let unit = units.get(i).copied().unwrap_or("H/s");
    if v >= 100.0 || i == 0 {
        format!("{v:.0} {unit}")
    } else if v >= 10.0 {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.2} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_shown_with_separators_and_at_least_two_decimals() {
        assert_eq!(display(0), "0.00");
        assert_eq!(display(1), "0.00000001");
        assert_eq!(display(10), "0.0000001");
        assert_eq!(display(50_000_000), "0.50");
        assert_eq!(display(100_000_000), "1.00");
        assert_eq!(display(123_450_000_000), "1,234.50");
        assert_eq!(display(123_456_789_012), "1,234.56789012");
        assert_eq!(display(2_100_000_000_000_000), "21,000,000.00");
        assert_eq!(display(99_999_999), "0.99999999");
        assert_eq!(display(100_000_000_000), "1,000.00");
        assert_eq!(with_unit(500_000_000), "5.00 QBQ");
    }

    #[test]
    fn what_is_shown_parses_back_to_the_same_qubit() {
        for q in [
            1u64,
            7,
            99_999_999,
            100_000_000,
            100_000_001,
            123_456_789_012,
            2_100_000_000_000_000,
        ] {
            assert_eq!(parse(&display(q)), Ok(q), "{q}");
        }
    }

    #[test]
    fn typed_amounts_are_parsed_exactly() {
        assert_eq!(parse("1"), Ok(100_000_000));
        assert_eq!(parse(" 1.5 "), Ok(150_000_000));
        assert_eq!(parse(".5"), Ok(50_000_000));
        assert_eq!(parse("5."), Ok(500_000_000));
        assert_eq!(parse("0.00000001"), Ok(1));
        assert_eq!(parse("0.1"), Ok(10_000_000));
        // 0.1 + 0.2 has no exact binary form; here it is exact.
        assert_eq!(parse("0.3"), Ok(30_000_000));
        assert_eq!(parse("21000000"), Ok(2_100_000_000_000_000));
        assert_eq!(parse("1,000.25"), Ok(100_025_000_000));
    }

    #[test]
    fn anything_else_is_refused_with_a_reason() {
        assert_eq!(parse(""), Err(AmountError::Empty));
        assert_eq!(parse("   "), Err(AmountError::Empty));
        assert_eq!(parse("."), Err(AmountError::NotANumber));
        assert_eq!(parse("-1"), Err(AmountError::NotANumber));
        assert_eq!(parse("+1"), Err(AmountError::NotANumber));
        assert_eq!(parse("1e3"), Err(AmountError::NotANumber));
        assert_eq!(parse("1.2.3"), Err(AmountError::NotANumber));
        assert_eq!(parse("1.2,3"), Err(AmountError::NotANumber));
        assert_eq!(parse("abc"), Err(AmountError::NotANumber));
        assert_eq!(parse("1 000"), Err(AmountError::NotANumber));
        assert_eq!(parse("0.000000001"), Err(AmountError::TooPrecise));
        assert_eq!(parse("21000000.00000001"), Err(AmountError::TooLarge));
        assert_eq!(parse("99999999999999999999999"), Err(AmountError::TooLarge));
        assert_eq!(parse("0"), Err(AmountError::Zero));
        assert_eq!(parse("0.00"), Err(AmountError::Zero));
        for e in [
            AmountError::Empty,
            AmountError::NotANumber,
            AmountError::TooPrecise,
            AmountError::TooLarge,
            AmountError::Zero,
        ] {
            assert!(!e.to_string().is_empty());
        }
    }

    #[test]
    fn hashrates_have_a_unit() {
        assert_eq!(hashrate(0.0), "0 H/s");
        assert_eq!(hashrate(f64::NAN), "0 H/s");
        assert_eq!(hashrate(950.0), "950 H/s");
        assert_eq!(hashrate(1_250.0), "1.25 kH/s");
        assert_eq!(hashrate(12_500_000.0), "12.5 MH/s");
        assert_eq!(hashrate(229_357_000.0), "229 MH/s");
    }
}
