use std::{future::Future, sync::Arc, time::Duration};

use altrbox_core::{
    error::{AltrboxError, ErrorCode, Result},
    ports::{MailConnector, MailSession},
    types::Credentials,
};
use async_imap::{Client, error::Error};
use async_trait::async_trait;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{TlsConnector, rustls::ClientConfig};

use crate::session::GmailSession;

pub(crate) const COMMAND: Duration = Duration::from_secs(60);
pub(crate) const DOWNLOAD: Duration = Duration::from_secs(120);
const CONNECT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct GmailConnector;

impl GmailConnector {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl MailConnector for GmailConnector {
    async fn connect(&self, credentials: &Credentials) -> Result<Box<dyn MailSession>> {
        if !credentials.host.eq_ignore_ascii_case("imap.gmail.com") || credentials.port != 993 {
            return Err(AltrboxError::new(
                ErrorCode::InvalidInput,
                "Se requiere imap.gmail.com:993",
            ));
        }
        let config = tls_config()?;
        let name = "imap.gmail.com".try_into().map_err(|_| network())?;
        let client = timed(CONNECT, async {
            let tcp = TcpStream::connect(("imap.gmail.com", 993)).await.map_err(|_| network())?;
            let tls = TlsConnector::from(Arc::new(config))
                .connect(name, tcp)
                .await
                .map_err(|_| network())?;
            greet(tls).await
        })
        .await?;
        let session = sign_in(client, &credentials.email, credentials.password.expose()).await?;
        Ok(Box::new(session))
    }
}

pub(crate) fn tls_config() -> Result<ClientConfig> {
    // La aplicación puede habilitar otro proveedor de rustls en otros módulos.
    let provider = tokio_rustls::rustls::crypto::aws_lc_rs::default_provider();
    Ok(ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| network())?
        .with_platform_verifier()
        .map_err(|_| network())?
        .with_no_client_auth())
}

async fn greet<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug>(
    stream: T,
) -> Result<Client<T>> {
    use async_imap::imap_proto::{Response, Status};

    let mut client = Client::new(stream);
    let greeting = client.read_response().await.map_err(|_| network())?.ok_or_else(network)?;
    if !matches!(greeting.parsed(), Response::Data { status: Status::Ok, .. }) {
        return Err(network());
    }
    Ok(client)
}

#[cfg(any(test, feature = "testing"))]
pub(crate) async fn login<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug>(
    stream: T,
    email: &str,
    password: &str,
) -> Result<GmailSession<T>> {
    let client = timed(CONNECT, greet(stream)).await?;
    sign_in(client, email, password).await
}

async fn sign_in<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug>(
    client: Client<T>,
    email: &str,
    password: &str,
) -> Result<GmailSession<T>> {
    let mut inner = timed(COMMAND, async {
        client.login(email, password).await.map_err(|(error, _)| classify(error, true))
    })
    .await?;
    let capabilities = command(COMMAND, inner.capabilities()).await?;
    let supports_move = capabilities.iter().any(|cap| match cap {
        async_imap::types::Capability::Atom(name) => name.eq_ignore_ascii_case("MOVE"),
        _ => false,
    });
    Ok(GmailSession { inner, supports_move })
}

pub(crate) async fn timed<T>(
    duration: Duration,
    future: impl Future<Output = Result<T>>,
) -> Result<T> {
    timeout(duration, future).await.map_err(|_| network())?
}

pub(crate) async fn command<T>(
    duration: Duration,
    future: impl Future<Output = async_imap::error::Result<T>>,
) -> Result<T> {
    timed(duration, async { future.await.map_err(|error| classify(error, false)) }).await
}

pub(crate) fn network() -> AltrboxError {
    AltrboxError::new(ErrorCode::Network, "No se pudo completar la comunicación con Gmail")
}

pub(crate) fn classify(error: Error, login: bool) -> AltrboxError {
    if let Error::No(response) | Error::Bad(response) = &error {
        let response = response.to_ascii_lowercase();
        if ["too many simultaneous connections", "throttled", "overquota"]
            .iter()
            .any(|marker| response.contains(marker))
        {
            return AltrboxError::new(
                ErrorCode::RateLimited,
                "Gmail limitó temporalmente el acceso",
            );
        }
        if login && matches!(error, Error::No(_)) {
            return AltrboxError::new(ErrorCode::AuthFailed, "Gmail rechazó las credenciales");
        }
    }
    if matches!(error, Error::Validate(_)) {
        return AltrboxError::new(ErrorCode::InvalidInput, "Texto no válido para IMAP");
    }
    network()
}
