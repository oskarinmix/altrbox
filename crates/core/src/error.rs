use serde::Serialize;

pub type Result<T> = std::result::Result<T, AltrboxError>;

/// Stable codes: the UI picks its text from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Password rejected or revoked.
    AuthFailed,
    /// Offline, timed out or disconnected. Can be retried.
    Network,
    /// Server limit or too many connections. Retry after a wait.
    RateLimited,
    /// Gmail does not expose "All Mail" over IMAP.
    AllMailHidden,
    /// The server lacks something essential, such as MOVE.
    Unsupported,
    /// The stored UIDs are no longer valid.
    UidValidityChanged,
    NotFound,
    AlreadyExists,
    /// The preview expired or was already used.
    PreviewExpired,
    /// The receipts and codes warning has not been accepted.
    ConfirmationRequired,
    /// The operation is no longer in a state that allows this.
    InvalidState,
    /// Web address rejected for safety.
    BlockedUrl,
    /// The system keychain is not available.
    SecretsUnavailable,
    InvalidInput,
    Storage,
    Internal,
}

/// `message` is for diagnostics: it never includes passwords, subjects or addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct AltrboxError {
    pub code: ErrorCode,
    pub message: String,
}

impl AltrboxError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(self.code, ErrorCode::Network | ErrorCode::RateLimited)
    }
}
