//! Altrbox's IMAP connection to Gmail.

mod connect;
mod parse;
mod session;
mod utf7;

pub use connect::GmailConnector;

/// Signs in over a fake connection. Only for other modules' tests.
#[cfg(feature = "testing")]
pub async fn login_over<T>(
    stream: T,
    credentials: &altrbox_core::Credentials,
) -> altrbox_core::Result<Box<dyn altrbox_core::MailSession>>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + std::fmt::Debug + 'static,
{
    let session = connect::login(stream, &credentials.email, credentials.password.expose()).await?;
    Ok(Box::new(session))
}

#[cfg(test)]
#[path = "../tests/support/imap.rs"]
mod tests;
