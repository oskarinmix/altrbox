use serde::Serialize;

pub type Result<T> = std::result::Result<T, AltrboxError>;

/// Códigos estables: la interfaz decide el texto a partir de ellos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Contraseña rechazada o revocada.
    AuthFailed,
    /// Sin conexión, tiempo agotado o conexión cortada. Se puede reintentar.
    Network,
    /// Límite del servidor o demasiadas conexiones. Reintentar con espera.
    RateLimited,
    /// Gmail no expone "Todos" por IMAP.
    AllMailHidden,
    /// El servidor no admite algo imprescindible, como MOVE.
    Unsupported,
    /// Los UID guardados ya no valen.
    UidValidityChanged,
    NotFound,
    AlreadyExists,
    /// La vista previa caducó o ya se usó.
    PreviewExpired,
    /// Falta aceptar el aviso de recibos y códigos.
    ConfirmationRequired,
    /// La operación ya no está en un estado que permita esto.
    InvalidState,
    /// Dirección web rechazada por seguridad.
    BlockedUrl,
    /// El llavero del sistema no está disponible.
    SecretsUnavailable,
    InvalidInput,
    Storage,
    Internal,
}

/// `message` es para diagnóstico: nunca incluye contraseñas, asuntos ni direcciones.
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
