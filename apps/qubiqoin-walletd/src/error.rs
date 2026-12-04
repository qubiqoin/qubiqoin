//! JSON-RPC errors with Bitcoin Core's numeric codes.
//!
//! An integration written for Bitcoin Core switches on these numbers, so a
//! condition that Bitcoin Core has a code for uses that code here.

use qubiqoin_client::ClientError;
use qubiqoin_wallet_core::WalletError;

pub const RPC_INVALID_REQUEST: i64 = -32600;
pub const RPC_METHOD_NOT_FOUND: i64 = -32601;
pub const RPC_INVALID_PARAMS: i64 = -32602;
pub const RPC_INTERNAL_ERROR: i64 = -32603;
pub const RPC_PARSE_ERROR: i64 = -32700;
/// `std::exception` thrown in command handling.
pub const RPC_MISC_ERROR: i64 = -1;
/// Unexpected type was passed as parameter.
pub const RPC_TYPE_ERROR: i64 = -3;
/// Unspecified problem with the wallet.
pub const RPC_WALLET_ERROR: i64 = -4;
/// Invalid address or key.
pub const RPC_INVALID_ADDRESS_OR_KEY: i64 = -5;
/// Not enough funds in the wallet.
pub const RPC_WALLET_INSUFFICIENT_FUNDS: i64 = -6;
/// Invalid, missing or duplicate parameter.
pub const RPC_INVALID_PARAMETER: i64 = -8;
/// Still downloading initial blocks.
pub const RPC_CLIENT_IN_INITIAL_DOWNLOAD: i64 = -10;
/// Keypool ran out, call keypoolrefill first.
pub const RPC_WALLET_KEYPOOL_RAN_OUT: i64 = -12;
/// Enter the wallet passphrase with walletpassphrase first.
pub const RPC_WALLET_UNLOCK_NEEDED: i64 = -13;
/// The wallet passphrase entered was incorrect.
pub const RPC_WALLET_PASSPHRASE_INCORRECT: i64 = -14;
/// Error parsing or validating structure in raw format.
pub const RPC_DESERIALIZATION_ERROR: i64 = -22;
/// General error during transaction or block submission.
pub const RPC_VERIFY_ERROR: i64 = -25;
/// Transaction or block was rejected by network rules.
pub const RPC_VERIFY_REJECTED: i64 = -26;
/// RPC method is deprecated (used for the `dummy` arguments).
pub const RPC_METHOD_DEPRECATED: i64 = -32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

pub type Rr<T> = Result<T, RpcError>;

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn param(message: impl Into<String>) -> Self {
        Self::new(RPC_INVALID_PARAMETER, message)
    }
    pub fn type_error(message: impl Into<String>) -> Self {
        Self::new(RPC_TYPE_ERROR, message)
    }
    pub fn wallet(message: impl Into<String>) -> Self {
        Self::new(RPC_WALLET_ERROR, message)
    }
    pub fn address(message: impl Into<String>) -> Self {
        Self::new(RPC_INVALID_ADDRESS_OR_KEY, message)
    }
    pub fn locked() -> Self {
        Self::new(
            RPC_WALLET_UNLOCK_NEEDED,
            "Error: Please enter the wallet passphrase with walletpassphrase first.",
        )
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(RPC_INTERNAL_ERROR, message)
    }
    /// The HTTP status Bitcoin Core answers this error with.
    pub fn http_status(&self) -> u16 {
        match self.code {
            RPC_INVALID_REQUEST | RPC_PARSE_ERROR => 400,
            RPC_METHOD_NOT_FOUND => 404,
            _ => 500,
        }
    }
}

impl From<WalletError> for RpcError {
    fn from(e: WalletError) -> Self {
        let text = e.to_string();
        let code = match &e {
            WalletError::InsufficientFunds { .. } => {
                return Self::new(
                    RPC_WALLET_INSUFFICIENT_FUNDS,
                    format!("Insufficient funds ({text})"),
                );
            }
            WalletError::Locked | WalletError::WatchOnly => return Self::locked(),
            WalletError::Unlock | WalletError::WrongPassphrase => RPC_WALLET_PASSPHRASE_INCORRECT,
            WalletError::Source(m) if m.contains("rejected:") => RPC_VERIFY_REJECTED,
            WalletError::Refused(m) if m.contains("not synchronised") => {
                RPC_CLIENT_IN_INITIAL_DOWNLOAD
            }
            WalletError::Psqt(m) if m.starts_with("malformed") => RPC_DESERIALIZATION_ERROR,
            WalletError::Psqt(_) | WalletError::Consensus(_) => RPC_VERIFY_ERROR,
            WalletError::Invalid(_) | WalletError::Name(_) | WalletError::Descriptor(_) => {
                RPC_INVALID_PARAMETER
            }
            _ => RPC_WALLET_ERROR,
        };
        Self::new(code, text)
    }
}

impl From<ClientError> for RpcError {
    fn from(e: ClientError) -> Self {
        match e {
            ClientError::Rejected { rule, message } => {
                Self::new(RPC_VERIFY_REJECTED, format!("{message} ({rule})"))
            }
            other => Self::new(RPC_MISC_ERROR, other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallet_errors_get_bitcoin_core_codes() {
        let e: RpcError = WalletError::InsufficientFunds {
            needed: 2,
            available: 1,
        }
        .into();
        assert_eq!(e.code, -6);
        assert!(e.message.starts_with("Insufficient funds"));
        assert_eq!(RpcError::from(WalletError::Locked).code, -13);
        assert_eq!(RpcError::from(WalletError::WatchOnly).code, -13);
        assert_eq!(RpcError::from(WalletError::Unlock).code, -14);
        assert_eq!(
            RpcError::from(WalletError::FeeAboveCeiling { fee: 2, ceiling: 1 }).code,
            -4
        );
        assert_eq!(
            RpcError::from(WalletError::Source("rejected: dust: x".into())).code,
            -26
        );
        assert_eq!(
            RpcError::from(WalletError::Psqt("malformed: x".into())).code,
            -22
        );
        assert_eq!(RpcError::from(WalletError::Psqt("x".into())).code, -25);
        assert_eq!(RpcError::new(RPC_METHOD_NOT_FOUND, "").http_status(), 404);
        assert_eq!(RpcError::new(RPC_PARSE_ERROR, "").http_status(), 400);
        assert_eq!(RpcError::locked().http_status(), 500);
    }
}
