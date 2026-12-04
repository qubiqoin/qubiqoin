//! What the wallet prints: a JSON value, or the same value as plain text.

use qubiqoin_client::ClientError;
use qubiqoin_client::amount::{AmountError, format_qbq};
use qubiqoin_wallet_core::{SourceError, WalletError};
use serde_json::Value;

/// Why a command did not do its work. The text is for the user and never
/// contains a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail(pub String);

pub type R<T> = Result<T, Fail>;

pub fn fail<T>(message: impl Into<String>) -> R<T> {
    Err(Fail(message.into()))
}

impl From<WalletError> for Fail {
    fn from(e: WalletError) -> Self {
        Fail(e.to_string())
    }
}
impl From<ClientError> for Fail {
    fn from(e: ClientError) -> Self {
        Fail(e.to_string())
    }
}
impl From<SourceError> for Fail {
    fn from(e: SourceError) -> Self {
        Fail(e.to_string())
    }
}
impl From<AmountError> for Fail {
    fn from(e: AmountError) -> Self {
        Fail(e.to_string())
    }
}

/// An amount as the wallet prints it: decimal QBQ, eight fractional digits,
/// as a string (a JSON consumer never has to trust a float with money).
pub fn qbq(qubit: u64) -> Value {
    Value::String(format_qbq(qubit))
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Null => "-".to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn render(v: &Value, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    match v {
        Value::Object(map) => {
            for (k, value) in map {
                match value {
                    Value::Object(inner) if !inner.is_empty() => {
                        out.push_str(&format!("{pad}{k}:\n"));
                        render(value, indent + 1, out);
                    }
                    Value::Array(items) if !items.is_empty() => {
                        out.push_str(&format!("{pad}{k}:\n"));
                        render(value, indent + 1, out);
                    }
                    Value::Array(_) | Value::Object(_) => {
                        out.push_str(&format!("{pad}{k}: (none)\n"));
                    }
                    _ => out.push_str(&format!("{pad}{k}: {}\n", scalar(value))),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                match item {
                    Value::Object(_) | Value::Array(_) => {
                        out.push_str(&format!("{pad}-\n"));
                        render(item, indent + 1, out);
                    }
                    _ => out.push_str(&format!("{pad}- {}\n", scalar(item))),
                }
            }
        }
        _ => out.push_str(&format!("{pad}{}\n", scalar(v))),
    }
}

/// The value as indented plain text.
pub fn plain(v: &Value) -> String {
    let mut out = String::new();
    render(v, 0, &mut out);
    out
}

/// Prints the result of a command.
pub fn emit(json: bool, v: &Value) {
    if v.is_null() {
        return;
    }
    if json {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    } else {
        print!("{}", plain(v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn amounts_are_strings_with_eight_digits() {
        assert_eq!(qbq(1), json!("0.00000001"));
        assert_eq!(qbq(150_000_000), json!("1.50000000"));
    }

    #[test]
    fn plain_text_shows_every_field() {
        let v = json!({
            "balance": {"available": "1.00000000", "immature": "0.00000000"},
            "height": 12,
            "names": [],
            "nodes": [{"url": "http://127.0.0.1:1", "state": "in use"}],
            "none": null,
            "warnings": ["a", "b"],
        });
        let text = plain(&v);
        assert!(
            text.contains("balance:\n  available: 1.00000000\n"),
            "{text}"
        );
        assert!(text.contains("height: 12\n"), "{text}");
        assert!(text.contains("names: (none)\n"), "{text}");
        assert!(text.contains("nodes:\n  -\n    state: in use\n"), "{text}");
        assert!(text.contains("none: -\n"), "{text}");
        assert!(text.contains("warnings:\n  - a\n  - b\n"), "{text}");
    }
}
