//! Time, as the updater sees it.
//!
//! The updater compares the expiry of a manifest with the clock of the
//! machine. A production build always uses the system clock: there is no
//! function, parameter or setting through which a caller can hand it another
//! time. Test builds can (`testkit::TestClock`).

use std::time::{SystemTime, UNIX_EPOCH};

/// A source of the current time in Unix seconds (UTC).
pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> u64;
}

/// The clock of the machine. A clock before 1970 reads as 0, which makes
/// nothing look expired and everything look stale.
pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}

/// `secs` (Unix time) as `YYYY-MM-DD HH:MM UTC`, for messages and for the
/// signing tool. Years beyond 9999 are printed with as many digits as they
/// have.
pub fn utc_text(secs: u64) -> String {
    let days = secs / 86_400;
    let rest = secs % 86_400;
    // Civil date from a day count (Howard Hinnant's algorithm), for the
    // proleptic Gregorian calendar; `days` counts from 1970-01-01.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_text_matches_known_dates() {
        for (secs, text) in [
            (0, "1970-01-01 00:00 UTC"),
            (59, "1970-01-01 00:00 UTC"),
            (86_399, "1970-01-01 23:59 UTC"),
            (86_400, "1970-01-02 00:00 UTC"),
            (951_782_400, "2000-02-29 00:00 UTC"),
            (951_868_800, "2000-03-01 00:00 UTC"),
            (1_709_164_800, "2024-02-29 00:00 UTC"),
            (1_800_000_000, "2027-01-15 08:00 UTC"),
            (1_802_592_000, "2027-02-14 08:00 UTC"),
            (4_102_444_800, "2100-01-01 00:00 UTC"),
            (4_107_542_400, "2100-03-01 00:00 UTC"),
        ] {
            assert_eq!(utc_text(secs), text, "{secs}");
        }
        // Does not panic at the end of time.
        assert!(utc_text(u64::MAX).ends_with(" UTC"));
    }

    #[test]
    fn the_system_clock_is_after_2025() {
        assert!(SystemClock.now() > 1_750_000_000);
    }
}
