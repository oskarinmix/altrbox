//! Unsubscribe method selection and web connections to public destinations.

mod headers;
mod safe_http;

use altrbox_core::{
    error::Result,
    ports::WebActions,
    types::{FetchedImage, UnsubscribeHeaders, UnsubscribeMethod},
};
use async_trait::async_trait;

pub struct WebClient {
    http: safe_http::SafeHttp,
}

impl WebClient {
    pub fn new() -> Result<Self> {
        Ok(Self { http: safe_http::SafeHttp::new()? })
    }

    #[cfg(test)]
    fn for_test(
        address: std::net::SocketAddr,
        resolve: impl Fn(&str) -> Vec<std::net::SocketAddr> + Send + Sync + 'static,
    ) -> Self {
        Self { http: safe_http::SafeHttp::for_test(address, resolve) }
    }
}

#[async_trait]
impl WebActions for WebClient {
    fn unsubscribe_method(&self, headers: &UnsubscribeHeaders) -> UnsubscribeMethod {
        headers::method(headers)
    }

    async fn one_click_unsubscribe(&self, url: &str) -> Result<()> {
        self.http.unsubscribe(url).await
    }

    async fn fetch_image(&self, url: &str) -> Result<FetchedImage> {
        self.http.image(url).await
    }
}

#[cfg(test)]
mod tests;
