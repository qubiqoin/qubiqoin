//! JSON as the daemon writes and reads it.
//!
//! Amounts leave the daemon as JSON numbers with exactly eight fractional
//! digits, written from integers ([`Jv::Amount`]), and enter it as the
//! exact characters the client sent ([`Param::amount`]): a number token or
//! a string, parsed as a decimal. No amount passes through a binary float
//! in either direction.

use qubiqoin_client::amount::{AmountError, format_qbq_signed, parse_qbq};
use serde::Deserialize;
use serde::de::{MapAccess, Visitor};
use serde_json::value::RawValue;

/// A JSON value to write.
#[derive(Clone, Debug, PartialEq)]
pub enum Jv {
    Null,
    Bool(bool),
    Int(i128),
    /// Qubit, written as decimal QBQ with exactly eight fractional digits.
    /// A debit is negative.
    Amount(i128),
    Str(String),
    Arr(Vec<Jv>),
    Obj(Vec<(String, Jv)>),
}

impl Jv {
    pub fn write(&self, out: &mut String) {
        match self {
            Jv::Null => out.push_str("null"),
            Jv::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Jv::Int(i) => out.push_str(&i.to_string()),
            Jv::Amount(q) => out.push_str(&format_qbq_signed(*q)),
            Jv::Str(s) => out.push_str(&serde_json::Value::String(s.clone()).to_string()),
            Jv::Arr(v) => {
                out.push('[');
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    x.write(out);
                }
                out.push(']');
            }
            Jv::Obj(v) => {
                out.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::Value::String(k.clone()).to_string());
                    out.push(':');
                    x.write(out);
                }
                out.push('}');
            }
        }
    }

    pub fn to_json_string(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }

    /// An amount in qubit that the wallet holds or received.
    pub fn amount(qubit: u64) -> Jv {
        Jv::Amount(i128::from(qubit))
    }

    /// An amount in qubit that left the wallet: written negative.
    pub fn debit(qubit: u64) -> Jv {
        Jv::Amount(-i128::from(qubit))
    }

    /// Adds a field to an object; does nothing to another value.
    pub fn with(mut self, key: &str, value: impl Into<Jv>) -> Jv {
        if let Jv::Obj(fields) = &mut self {
            fields.push((key.to_string(), value.into()));
        }
        self
    }
}

impl From<bool> for Jv {
    fn from(v: bool) -> Self {
        Jv::Bool(v)
    }
}
impl From<u64> for Jv {
    fn from(v: u64) -> Self {
        Jv::Int(i128::from(v))
    }
}
impl From<u32> for Jv {
    fn from(v: u32) -> Self {
        Jv::Int(i128::from(v))
    }
}
impl From<i64> for Jv {
    fn from(v: i64) -> Self {
        Jv::Int(i128::from(v))
    }
}
impl From<usize> for Jv {
    fn from(v: usize) -> Self {
        Jv::Int(v as i128)
    }
}
impl From<&str> for Jv {
    fn from(v: &str) -> Self {
        Jv::Str(v.to_string())
    }
}
impl From<String> for Jv {
    fn from(v: String) -> Self {
        Jv::Str(v)
    }
}
impl From<Vec<Jv>> for Jv {
    fn from(v: Vec<Jv>) -> Self {
        Jv::Arr(v)
    }
}
impl<T: Into<Jv>> From<Option<T>> for Jv {
    fn from(v: Option<T>) -> Self {
        v.map_or(Jv::Null, Into::into)
    }
}

/// `obj! {"key" => value, ..}`: a JSON object with its fields in this order.
#[macro_export]
macro_rules! obj {
    ($($k:literal => $v:expr),* $(,)?) => {
        $crate::json::Jv::Obj(vec![$(($k.to_string(), $crate::json::Jv::from($v))),*])
    };
}

/// One positional parameter of a request, with its characters as sent.
#[derive(Clone, Debug)]
pub struct Param(pub Box<RawValue>);

impl Param {
    pub fn raw(&self) -> &str {
        self.0.get().trim()
    }
    pub fn is_null(&self) -> bool {
        self.raw() == "null"
    }
    pub fn str(&self) -> Option<String> {
        if !self.raw().starts_with('"') {
            return None;
        }
        serde_json::from_str::<String>(self.raw()).ok()
    }
    pub fn bool(&self) -> Option<bool> {
        match self.raw() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
    /// A non-negative integer written as digits only (no fraction, no
    /// exponent, no sign).
    pub fn u64(&self) -> Option<u64> {
        let t = self.raw();
        if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        t.parse().ok()
    }
    /// An integer that may be negative.
    pub fn i64(&self) -> Option<i64> {
        let t = self.raw();
        let digits = t.strip_prefix('-').unwrap_or(t);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        t.parse().ok()
    }
    /// The amount this parameter states, in qubit: a JSON number or a JSON
    /// string, read as a decimal from its exact characters.
    pub fn amount(&self) -> Result<u64, AmountError> {
        amount_from_raw(self.raw())
    }
    pub fn array(&self) -> Option<Vec<Param>> {
        if !self.raw().starts_with('[') {
            return None;
        }
        let items: Vec<Box<RawValue>> = serde_json::from_str(self.raw()).ok()?;
        Some(items.into_iter().map(Param).collect())
    }
    /// The fields of an object in the order sent, duplicates included.
    pub fn object(&self) -> Option<Vec<(String, Param)>> {
        if !self.raw().starts_with('{') {
            return None;
        }
        let fields: Fields = serde_json::from_str(self.raw()).ok()?;
        Some(fields.0)
    }
}

/// Reads an amount from the characters of a JSON value.
pub fn amount_from_raw(raw: &str) -> Result<u64, AmountError> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        let text: String = serde_json::from_str(raw).map_err(|_| AmountError::Malformed)?;
        return parse_qbq(&text);
    }
    if raw.starts_with(['{', '[']) || matches!(raw, "null" | "true" | "false") {
        return Err(AmountError::Malformed);
    }
    parse_qbq(raw)
}

struct Fields(Vec<(String, Param)>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Fields;
            fn expecting(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = map.next_entry::<String, Box<RawValue>>()? {
                    if out.len() >= 10_000 {
                        return Err(serde::de::Error::custom("too many fields"));
                    }
                    out.push((k, Param(v)));
                }
                Ok(Fields(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// One request as it arrived.
#[derive(Deserialize)]
pub struct RawRequest {
    #[serde(default)]
    pub jsonrpc: Option<String>,
    #[serde(default)]
    pub method: Option<Box<RawValue>>,
    #[serde(default)]
    pub params: Option<Box<RawValue>>,
    #[serde(default)]
    pub id: Option<Box<RawValue>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(raw: &str) -> Param {
        Param(RawValue::from_string(raw.to_string()).unwrap())
    }

    #[test]
    fn amounts_are_written_with_eight_digits_from_integers() {
        assert_eq!(Jv::amount(0).to_json_string(), "0.00000000");
        assert_eq!(Jv::amount(1).to_json_string(), "0.00000001");
        assert_eq!(Jv::amount(10_000_000).to_json_string(), "0.10000000");
        assert_eq!(Jv::debit(150_000_000).to_json_string(), "-1.50000000");
        // 2^53 + 1 qubit is not a binary float; it is written in full.
        assert_eq!(
            Jv::amount(9_007_199_254_740_993).to_json_string(),
            "90071992.54740993"
        );
        let o = obj! {"amount" => Jv::amount(5), "n" => 3u32, "s" => "a\"b", "none" => Jv::Null};
        assert_eq!(
            o.to_json_string(),
            r#"{"amount":0.00000005,"n":3,"s":"a\"b","none":null}"#
        );
    }

    #[test]
    fn amounts_are_read_from_their_exact_characters() {
        assert_eq!(p("0.1").amount(), Ok(10_000_000));
        assert_eq!(p("\"0.1\"").amount(), Ok(10_000_000));
        assert_eq!(p("0.00000001").amount(), Ok(1));
        assert_eq!(p("1").amount(), Ok(100_000_000));
        assert_eq!(p("0.10000000").amount(), Ok(10_000_000));
        assert_eq!(p("21000000").amount(), Ok(2_100_000_000_000_000));
        // Exponents, more than eight digits, signs and anything above the
        // supply are refused, as numbers and as strings.
        for bad in [
            "1e-8",
            "\"1e-8\"",
            "1E-8",
            "0.123456789",
            "\"0.123456789\"",
            "-1",
            "\"-0.5\"",
            "21000000.00000001",
            "99999999999",
            "null",
            "true",
            "[1]",
            "{}",
            "\"\"",
            "\" 1\"",
        ] {
            assert!(p(bad).amount().is_err(), "{bad}");
        }
        assert_eq!(p("-1").amount(), Err(AmountError::Negative));
        assert_eq!(p("0.123456789").amount(), Err(AmountError::TooPrecise));
        assert_eq!(p("21000001").amount(), Err(AmountError::AboveSupply));
    }

    #[test]
    fn parameters_keep_their_types_apart() {
        assert_eq!(p("\"x\"").str().as_deref(), Some("x"));
        assert_eq!(p("1").str(), None);
        assert_eq!(p("7").u64(), Some(7));
        assert_eq!(p("7.0").u64(), None);
        assert_eq!(p("\"7\"").u64(), None);
        assert_eq!(p("-7").i64(), Some(-7));
        assert_eq!(p("true").bool(), Some(true));
        assert!(p("null").is_null());
        let fields = p(r#"{"a":0.1,"b":"2","a":3}"#).object().unwrap();
        assert_eq!(
            fields.len(),
            3,
            "duplicates are kept so they can be refused"
        );
        assert_eq!(fields[0].0, "a");
        assert_eq!(fields[0].1.amount(), Ok(10_000_000));
        assert_eq!(p("[1,\"x\"]").array().unwrap().len(), 2);
        assert!(p("1").object().is_none() && p("1").array().is_none());
    }
}
