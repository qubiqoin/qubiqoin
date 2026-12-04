//! The error type of the node client.
//!
//! Text that came from a node is untrusted: it is cut to a short length and
//! stripped of control characters before it is put into an error. No error
//! carries a secret; this crate never sees one.

use qubiqoin_light::LightError;
use qubiqoin_wallet_core::SourceError;

/// The longest piece of node-supplied text an error repeats.
pub const MAX_ERROR_TEXT: usize = 300;

/// Why a request to a node did not produce a usable answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    /// The address of the node is not acceptable (scheme, host, credentials
    /// in the URL), or the combination of options is refused.
    #[error("configuration: {0}")]
    Config(String),
    /// The node could not be reached, did not answer in time, or closed the
    /// connection. Nothing is concluded about it.
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// The node answered with an error status. `code` and `message` are the
    /// node's own words, shortened.
    #[error("the node answered {status} {code}: {message}")]
    Http {
        status: u16,
        code: String,
        message: String,
    },
    /// The node keeps no data for this request (HTTP 501
    /// `not_available_in_this_mode`): ask an archive node.
    #[error("the node does not keep the data this request needs")]
    NotAvailable,
    /// The node refused a transaction; `rule` is the rule it named.
    #[error("transaction rejected ({rule}): {message}")]
    Rejected { rule: String, message: String },
    /// The answer was larger than the limit for its kind. It was not read
    /// to the end.
    #[error("the answer is larger than {limit} bytes")]
    TooLarge { limit: u64 },
    /// The answer does not have the documented shape, or failed a check
    /// against a verified header. The node that sent it is wrong or lying.
    #[error("invalid answer: {0}")]
    Invalid(String),
    /// No node is left that can be asked.
    #[error("no usable node: {0}")]
    NoNode(String),
}

impl ClientError {
    /// True when the error shows that the node served wrong data (as
    /// opposed to no data).
    pub fn is_fault(&self) -> bool {
        matches!(self, Self::Invalid(_) | Self::TooLarge { .. })
    }

    pub(crate) fn invalid(m: impl Into<String>) -> Self {
        Self::Invalid(m.into())
    }

    pub(crate) fn unavailable(m: impl Into<String>) -> Self {
        Self::Unavailable(m.into())
    }
}

/// Shortens node-supplied text and removes control characters.
pub fn clean_text(s: &str) -> String {
    let mut out: String = s
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ERROR_TEXT)
        .collect();
    if s.chars().count() > MAX_ERROR_TEXT {
        out.push_str("...");
    }
    out
}

impl From<ClientError> for SourceError {
    fn from(e: ClientError) -> Self {
        match e {
            ClientError::Rejected { rule, message } => Self::Rejected(format!("{rule}: {message}")),
            ClientError::Unavailable(m) => Self::Unavailable(m),
            other => Self::Unavailable(other.to_string()),
        }
    }
}

impl From<ClientError> for LightError {
    fn from(e: ClientError) -> Self {
        match e {
            ClientError::Invalid(m) => Self::Invalid(m),
            ClientError::Unavailable(m) => Self::Unavailable(m),
            other if other.is_fault() => Self::Invalid(other.to_string()),
            other => Self::Unavailable(other.to_string()),
        }
    }
}

impl From<LightError> for ClientError {
    fn from(e: LightError) -> Self {
        match e {
            LightError::Invalid(m) => Self::Invalid(m),
            LightError::Unavailable(m) => Self::Unavailable(m),
            other => Self::Unavailable(other.to_string()),
        }
    }
}

pub type Result<T> = core::result::Result<T, ClientError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_text_is_shortened_and_cleaned() {
        let long = "x".repeat(1000);
        let c = clean_text(&long);
        assert_eq!(c.len(), MAX_ERROR_TEXT + 3);
        assert_eq!(clean_text("a\nb\u{1b}[31mc\0"), "ab[31mc");
    }

    #[test]
    fn faults_and_failures_map_to_the_right_side() {
        let e: LightError = ClientError::invalid("x").into();
        assert!(e.is_fault());
        let e: LightError = ClientError::unavailable("x").into();
        assert!(!e.is_fault());
        let e: SourceError = ClientError::Rejected {
            rule: "dust".into(),
            message: "m".into(),
        }
        .into();
        assert!(matches!(e, SourceError::Rejected(_)));
        let e: SourceError = ClientError::NotAvailable.into();
        assert!(matches!(e, SourceError::Unavailable(_)));
    }
}
