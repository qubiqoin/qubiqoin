//! A minimal JSON writer and a UTC timestamp formatter.
//!
//! Kept in-tree so the benchmark depends on nothing beyond the cryptographic
//! crates it measures.

use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

/// A JSON value. Object keys keep their insertion order.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    UInt(u64),
    /// Written with three decimals. Non-finite values are written as `null`.
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn str(value: impl Into<String>) -> Json {
        Json::Str(value.into())
    }

    pub fn uint(value: usize) -> Json {
        Json::UInt(value as u64)
    }

    pub fn obj<const N: usize>(fields: [(&str, Json); N]) -> Json {
        Json::Obj(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    pub fn strings<S: AsRef<str>>(values: &[S]) -> Json {
        Json::Arr(values.iter().map(|v| Json::str(v.as_ref())).collect())
    }

    /// Pretty-printed document with a trailing newline.
    pub fn to_pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out.push('\n');
        out
    }

    fn is_scalar(&self) -> bool {
        !matches!(self, Json::Arr(_) | Json::Obj(_))
    }

    fn write(&self, out: &mut String, indent: usize) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Json::UInt(value) => {
                let _ = write!(out, "{value}");
            }
            Json::Num(value) if value.is_finite() => {
                let _ = write!(out, "{value:.3}");
            }
            Json::Num(_) => out.push_str("null"),
            Json::Str(value) => write_string(out, value),
            Json::Arr(items) if items.is_empty() => out.push_str("[]"),
            Json::Arr(items) if items.iter().all(Json::is_scalar) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    item.write(out, indent);
                }
                out.push(']');
            }
            Json::Arr(items) => {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    push_indent(out, indent + 1);
                    item.write(out, indent + 1);
                    out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
                }
                push_indent(out, indent);
                out.push(']');
            }
            Json::Obj(fields) if fields.is_empty() => out.push_str("{}"),
            Json::Obj(fields) => {
                out.push_str("{\n");
                for (i, (key, value)) in fields.iter().enumerate() {
                    push_indent(out, indent + 1);
                    write_string(out, key);
                    out.push_str(": ");
                    value.write(out, indent + 1);
                    out.push_str(if i + 1 < fields.len() { ",\n" } else { "\n" });
                }
                push_indent(out, indent);
                out.push('}');
            }
        }
    }
}

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn write_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `time` as an RFC 3339 UTC timestamp with second precision, for example
/// `2026-12-03T20:15:00Z`. Returns `None` if the clock is before 1970.
pub fn utc_rfc3339(time: SystemTime) -> Option<String> {
    let secs = time.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let days = i64::try_from(secs / 86_400).ok()?;
    let second_of_day = secs % 86_400;

    // Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
    // `civil_from_days`).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second_of_day / 3_600,
        second_of_day % 3_600 / 60,
        second_of_day % 60
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(secs: u64) -> String {
        utc_rfc3339(UNIX_EPOCH + Duration::from_secs(secs)).unwrap()
    }

    #[test]
    fn timestamps() {
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(at(1_709_251_200), "2024-03-01T00:00:00Z");
        assert_eq!(at(1_796_342_400), "2026-12-04T00:00:00Z");
    }

    #[test]
    fn clock_before_epoch_is_not_invented() {
        assert_eq!(utc_rfc3339(UNIX_EPOCH - Duration::from_secs(1)), None);
    }

    #[test]
    fn escaping() {
        // U+00E9 is above ASCII and must pass through unescaped.
        let doc = Json::str("a\"b\\c\nd\u{1}\u{e9}").to_pretty();
        assert_eq!(doc, "\"a\\\"b\\\\c\\nd\\u0001\u{e9}\"\n");
    }

    #[test]
    fn layout() {
        let doc = Json::obj([
            ("n", Json::UInt(3)),
            ("x", Json::Num(1.5)),
            ("bad", Json::Num(f64::NAN)),
            ("list", Json::Arr(vec![Json::UInt(1), Json::UInt(2)])),
            ("empty", Json::Arr(Vec::new())),
            (
                "nested",
                Json::Arr(vec![Json::obj([("ok", Json::Bool(true))])]),
            ),
            ("none", Json::Null),
        ])
        .to_pretty();
        let expected = "{\n  \"n\": 3,\n  \"x\": 1.500,\n  \"bad\": null,\n  \"list\": [1, 2],\n  \"empty\": [],\n  \"nested\": [\n    {\n      \"ok\": true\n    }\n  ],\n  \"none\": null\n}\n";
        assert_eq!(doc, expected);
    }
}
