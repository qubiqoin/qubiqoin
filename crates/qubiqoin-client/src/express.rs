//! Q-Express v1. Wallet-only fee policy for ordinary signed QBQ payments.
//! A higher rate can influence ordering. No estimate proves inclusion, and
//! no pending output received from a third party becomes spendable here.

/// Maximum number of recipients in a wallet batch, excluding change.
/// The transaction size, dust and absolute fee checks still apply.
pub const MAX_RECIPIENTS: usize = 1_000;

/// Maximum Express rate, in qubits per 1,000 serialized bytes.
pub const MAX_RATE: u64 = 10_000;

/// Calculate the opt-in Express quote. A node cannot push the rate beyond
/// twice the standard quote or the hard limit. Never silently substitute a
/// lower rate for a requested premium. The signer must separately enforce
/// its total fee ceiling and bind the exact approved inputs and outputs.
pub fn rate(normal: u64, next: u64, min_relay: u64) -> Option<u64> {
    let base = normal.max(min_relay).max(1_000);
    if base > MAX_RATE {
        return None;
    }
    let lowest = base + base.div_ceil(4);
    let highest = (2 * base).min(MAX_RATE);
    (lowest <= highest).then(|| next.clamp(lowest, highest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premium_is_explicit_and_capped() {
        assert_eq!(rate(0, 0, 0), Some(1_250));
        assert_eq!(rate(1_001, 0, 0), Some(1_252));
        assert_eq!(rate(1_000, 1_800, 1_000), Some(1_800));
        assert_eq!(rate(1_000, u64::MAX, 0), Some(2_000));
        assert_eq!(rate(1_000, 1_000, 8_000), Some(MAX_RATE));
        assert_eq!(rate(8_001, 9_000, 1_000), None);
        assert_eq!(rate(u64::MAX, 0, 0), None);
        assert_eq!(rate(1_000, 0, u64::MAX), None);
    }

    #[test]
    fn every_quote_obeys_the_rate_bounds() {
        for base in 1_000..=MAX_RATE {
            for target in [0, base, 7_500, u64::MAX] {
                match rate(base, target, 0) {
                    Some(r) => {
                        assert!(4 * r >= 5 * base);
                        assert!(r <= base * 2 && r <= MAX_RATE);
                    }
                    None => assert!(5 * base > 4 * MAX_RATE),
                }
            }
        }
    }
}
