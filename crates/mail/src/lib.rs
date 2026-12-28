//! Conexión IMAP de Grust con Gmail.

mod connect;
mod parse;
mod session;
mod utf7;

pub use connect::GmailConnector;

/// Inicia sesión sobre una conexión simulada. Solo para pruebas de otros módulos.
#[cfg(feature = "testing")]
pub async fn login_over<T>(
    stream: T,
    credentials: &grust_core::Credentials,
) -> grust_core::Result<Box<dyn grust_core::MailSession>>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + std::fmt::Debug + 'static,
{
    let session = connect::login(stream, &credentials.email, credentials.password.expose()).await?;
    Ok(Box::new(session))
}

#[cfg(test)]
#[path = "../tests/support/imap.rs"]
mod tests;
