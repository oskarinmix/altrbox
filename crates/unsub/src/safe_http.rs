use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use altrbox_core::{
    error::{AltrboxError, ErrorCode, Result},
    types::FetchedImage,
};
use reqwest::{Client, ClientBuilder, Method, Response, StatusCode, header};
use url::{Host, Url};

use crate::headers::{ONE_CLICK, web_url};

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_IMAGE_BYTES: usize = 5_000_000;
const MAX_REDIRECTS: usize = 3;

pub(crate) struct SafeHttp {
    direct: Client,
    #[cfg(test)]
    test: Option<TestNetwork>,
}

#[cfg(test)]
type TestResolver = dyn Fn(&str) -> Vec<SocketAddr> + Send + Sync;

#[cfg(test)]
struct TestNetwork {
    address: SocketAddr,
    resolve: Box<TestResolver>,
}

impl SafeHttp {
    pub(crate) fn new() -> Result<Self> {
        Ok(Self {
            direct: build_client(client_builder())?,
            #[cfg(test)]
            test: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        address: SocketAddr,
        resolve: impl Fn(&str) -> Vec<SocketAddr> + Send + Sync + 'static,
    ) -> Self {
        let mut http = Self::new().unwrap();
        http.test = Some(TestNetwork { address, resolve: Box::new(resolve) });
        http
    }

    async fn resolve(&self, host: &str) -> Result<Vec<SocketAddr>> {
        #[cfg(test)]
        if let Some(test) = &self.test {
            return Ok((test.resolve)(host));
        }
        tokio::net::lookup_host((host, 443))
            .await
            .map(|addresses| addresses.collect())
            .map_err(|_| AltrboxError::new(ErrorCode::Network, "Could not resolve the destination"))
    }

    fn pinned_client(&self, host: &str, addresses: &[SocketAddr]) -> Result<Client> {
        // Keeps the name for TLS and uses only the resolved addresses.
        let builder = client_builder().resolve_to_addrs(host, addresses);
        #[cfg(test)]
        if self.test.as_ref().is_some_and(|test| addresses == [test.address]) {
            let ca = reqwest::Certificate::from_pem(include_bytes!("fixtures/ca.pem")).unwrap();
            return build_client(builder.tls_certs_only([ca]));
        }
        validate_addresses(addresses)?;
        build_client(builder)
    }

    async fn send(&self, url: &Url, method: Method) -> Result<Response> {
        let pinned;
        let client = match url.host() {
            Some(Host::Domain(host)) => {
                let addresses = self.resolve(host).await?;
                pinned = self.pinned_client(host, &addresses)?;
                &pinned
            }
            Some(Host::Ipv4(ip)) if public_ip(ip.into()) => &self.direct,
            Some(Host::Ipv6(ip)) if public_ip(ip.into()) => &self.direct,
            _ => return Err(blocked()),
        };

        let is_post = method == Method::POST;
        let mut request = client.request(method, url.clone());
        if is_post {
            request = request
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(ONE_CLICK);
        }
        request.send().await.map_err(|_| network_error())
    }

    pub(crate) async fn unsubscribe(&self, raw: &str) -> Result<()> {
        within_timeout(async {
            let url = secure_url(web_url(raw))?;
            let response = self.send(&url, Method::POST).await?;
            check_success(response.status())
        })
        .await
    }

    pub(crate) async fn image(&self, raw: &str) -> Result<FetchedImage> {
        within_timeout(async {
            let mut url = secure_url(web_url(raw))?;
            for _ in 0..MAX_REDIRECTS {
                let response = self.send(&url, Method::GET).await?;
                if !matches!(
                    response.status(),
                    StatusCode::MOVED_PERMANENTLY
                        | StatusCode::FOUND
                        | StatusCode::SEE_OTHER
                        | StatusCode::TEMPORARY_REDIRECT
                        | StatusCode::PERMANENT_REDIRECT
                ) {
                    return read_image(raw, response).await;
                }
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(blocked)?;
                url = redirect_target(&url, location)?;
            }
            read_image(raw, self.send(&url, Method::GET).await?).await
        })
        .await
    }
}

fn client_builder() -> ClientBuilder {
    Client::builder()
        .tls_backend_rustls()
        .https_only(true)
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .user_agent("Altrbox")
}

fn build_client(builder: ClientBuilder) -> Result<Client> {
    builder
        .build()
        .map_err(|_| AltrboxError::new(ErrorCode::Internal, "Could not create the web client"))
}

async fn within_timeout<T>(operation: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(TIMEOUT, operation).await.map_err(|_| network_error())?
}

fn secure_url(url: Option<Url>) -> Result<Url> {
    url.filter(|url| {
        url.scheme() == "https"
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none()
    })
    .ok_or_else(blocked)
}

fn redirect_target(base: &Url, location: &str) -> Result<Url> {
    if location.chars().any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\') {
        return Err(blocked());
    }
    let first_segment = location.split(['/', '?', '#']).next().unwrap_or_default();
    let target = if location.starts_with("//") {
        web_url(&format!("https:{location}"))
    } else if first_segment.contains(':') {
        web_url(location)
    } else {
        base.join(location).ok()
    };
    secure_url(target)
}

fn blocked() -> AltrboxError {
    AltrboxError::new(ErrorCode::BlockedUrl, "Blocked web destination")
}

fn network_error() -> AltrboxError {
    AltrboxError::new(ErrorCode::Network, "Web request failed")
}

fn check_success(status: StatusCode) -> Result<()> {
    if status.is_success() {
        Ok(())
    } else if status.is_redirection() {
        Err(blocked())
    } else if status == StatusCode::TOO_MANY_REQUESTS {
        Err(AltrboxError::new(ErrorCode::RateLimited, "The server rate-limited the web requests"))
    } else {
        Err(network_error())
    }
}

async fn read_image(raw: &str, mut response: Response) -> Result<FetchedImage> {
    check_success(response.status())?;
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let subtype = mime.strip_prefix("image/").unwrap_or_default();
    if subtype.is_empty()
        || !subtype
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^`_|~".contains(&byte))
        || subtype == "svg"
        || subtype == "svg+xml"
    {
        return Err(AltrboxError::new(ErrorCode::InvalidInput, "Unsupported image type"));
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| network_error())? {
        if chunk.len() > MAX_IMAGE_BYTES - bytes.len() {
            return Err(AltrboxError::new(
                ErrorCode::InvalidInput,
                "The image is larger than 5 MB",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(FetchedImage { url: raw.into(), mime, bytes })
}

pub(crate) fn validate_addresses(addresses: &[SocketAddr]) -> Result<()> {
    if addresses.is_empty() || addresses.iter().any(|address| !public_ip(address.ip())) {
        return Err(blocked());
    }
    Ok(())
}

pub(crate) fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && !matches!(
                    ip.octets(),
                    [0 | 224..=255, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [192, 88, 99, _]
                        | [198, 18 | 19, ..]
                )
        }
        IpAddr::V6(ip) => {
            // Only the global unicast block, excluding special assignments.
            let [first, second, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&first)
                && !matches!(
                    (first, second),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0x0fff)
                )
        }
    }
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn deadline_covers_the_whole_operation() {
    let start = tokio::time::Instant::now();
    let result = within_timeout(async {
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        Ok(())
    })
    .await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Network);
    assert_eq!(start.elapsed(), Duration::from_secs(15));
}
