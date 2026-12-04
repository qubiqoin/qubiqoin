//! The error type of the wallet.
//!
//! No variant carries a secret: not a word of a recovery phrase, not a
//! password, not a passphrase, not key material. Errors about a phrase name
//! the position of the wrong word, never the word.

use qubiqoin_core::CoreError;

/// Why a recovery phrase was refused. Positions count from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PhraseError {
    #[error("the phrase is empty")]
    Empty,
    #[error("a phrase has 24 words, found {found}")]
    WordCount { found: usize },
    #[error("word {position} contains a character that is not ASCII")]
    NonAscii { position: usize },
    #[error(
        "word {position} has no number: every word of a QUBIQOIN phrase is followed by a hyphen and two digits"
    )]
    MissingSuffix { position: usize },
    #[error("word {position} is not in the word list")]
    UnknownWord { position: usize },
    #[error("the number of word {position} must be two digits from 00 to 63")]
    BadSuffix { position: usize },
    #[error("position {position} is missing, repeated or out of order")]
    Position { position: usize },
    #[error("the phrase mixes words with and without positions")]
    MixedFormat,
    #[error("checksum failed: a word or a number is wrong, or this is not a QUBIQOIN phrase")]
    Checksum,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WalletError {
    #[error("recovery phrase: {0}")]
    Phrase(#[from] PhraseError),
    /// The operating system could not provide randomness. Nothing was
    /// generated; there is no fallback source.
    #[error("the operating system random number generator failed")]
    Randomness,
    /// The password is wrong or the file was changed. The two cannot be
    /// told apart, by design.
    #[error("wrong password or damaged file")]
    Unlock,
    #[error("wrong passphrase for this wallet")]
    WrongPassphrase,
    #[error("wallet file: {0}")]
    File(String),
    #[error("this wallet is watch-only and holds no keys")]
    WatchOnly,
    #[error("the wallet is locked")]
    Locked,
    #[error("chain source: {0}")]
    Source(String),
    /// Data from the chain source failed a check against a header.
    #[error("chain data rejected: {0}")]
    ChainData(String),
    /// A consensus rule of `qubiqoin-core` rejected a transaction.
    #[error("consensus: {0}")]
    Consensus(CoreError),
    #[error("insufficient funds: {needed} qubit needed, {available} qubit available")]
    InsufficientFunds { needed: u64, available: u64 },
    #[error("fee of {fee} qubit is above the ceiling of {ceiling} qubit")]
    FeeAboveCeiling { fee: u64, ceiling: u64 },
    #[error("signing was interrupted after {done} of {total} signatures")]
    SigningInterrupted { done: usize, total: usize },
    #[error("psqt: {0}")]
    Psqt(String),
    #[error("descriptor: {0}")]
    Descriptor(String),
    #[error("name: {0}")]
    Name(String),
    #[error("signed message: {0}")]
    Message(String),
    /// The wallet will not do this because it would put funds at risk.
    #[error("refused: {0}")]
    Refused(String),
    #[error("invalid: {0}")]
    Invalid(String),
}

impl From<CoreError> for WalletError {
    fn from(e: CoreError) -> Self {
        Self::Consensus(e)
    }
}

pub type Result<T> = core::result::Result<T, WalletError>;

pub(crate) fn invalid<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::Invalid(m.into()))
}

pub(crate) fn refused<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::Refused(m.into()))
}
