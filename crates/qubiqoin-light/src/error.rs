//! The error type of the light client.
//!
//! The distinction that matters is who is at fault. Data that fails
//! verification ([`LightError::Invalid`]) means the source that served it is
//! wrong or lying, and the client stops using that source. Data that could
//! not be served ([`LightError::Unavailable`]) proves nothing about anyone.
//!
//! No upstream counterpart: upstream's light client returned untyped errors,
//! which cannot carry that distinction.

/// Why a light-client operation did not produce a verified result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LightError {
    /// Served data failed verification. The source that served it is dropped.
    #[error("invalid: {0}")]
    Invalid(String),
    /// The source could not serve the data (offline, pruned, not found, tip
    /// moved between two requests). Nothing was verified and nothing is
    /// concluded about the source.
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// A header is dated further in the future than this computer's clock
    /// allows. The header is not invalid: it is looked at again later.
    #[error("header {height} is dated in the future")]
    Future { height: u64 },
    /// The caller asked for something that cannot be answered (a malformed
    /// name, a height above the verified tip).
    #[error("request: {0}")]
    Request(String),
    /// The local state could not be read or written.
    #[error("local state: {0}")]
    Local(String),
}

impl LightError {
    /// True when the error shows that the source served wrong data.
    pub fn is_fault(&self) -> bool {
        matches!(self, Self::Invalid(_))
    }
    pub(crate) fn invalid(m: impl Into<String>) -> Self {
        Self::Invalid(m.into())
    }
    pub(crate) fn unavailable(m: impl Into<String>) -> Self {
        Self::Unavailable(m.into())
    }
}

pub type Result<T> = core::result::Result<T, LightError>;
