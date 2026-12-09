// Huginn Client — the native, Discord-like desktop client for the Huginn network.
// Copyright (C) 2026 Artemii Fedotov (n45037)
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Affero General Public License as published
// by the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Affero General Public License for more details.
//
// You should have received a copy of the GNU Affero General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! A reqwest-backed HTTP client for GPUI's asset loader.
//!
//! GPUI's default `Application::new()` installs a null HTTP client, so remote
//! `img()` sources fail before the image decoder runs. This adapter lets GPUI
//! fetch provider previews and animated GIFs directly. It performs no caching
//! or re-hosting; the URL continues to point at the provider.

use std::{sync::Arc, time::Duration};

use futures_util::AsyncReadExt as _;
use gpui::http_client::{AsyncBody, HttpClient, Request, Response};
use reqwest::{Client, Method};

/// Upper bound for one remote image response.
const MAX_MEDIA_BYTES: usize = 32 * 1024 * 1024;

/// A GPUI HTTP client backed by reqwest and rustls.
#[derive(Clone)]
pub struct ReqwestHttpClient {
    client: Client,
}

impl ReqwestHttpClient {
    /// Builds a client with bounded timeouts for media and metadata requests.
    pub fn new() -> anyhow::Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(concat!("Huginn/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self { client })
    }

    /// The underlying reqwest client.
    pub fn client(&self) -> &Client {
        &self.client
    }
}

impl HttpClient for ReqwestHttpClient {
    fn type_name(&self) -> &'static str {
        "reqwest"
    }

    fn user_agent(&self) -> Option<&gpui::http_client::http::HeaderValue> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> futures_util::future::BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let client = self.client.clone();
        Box::pin(async move {
            let target = request.uri().to_string();
            let parsed = url::Url::parse(&target)?;
            if !media_url_allowed(&parsed) {
                anyhow::bail!("remote media must use HTTPS");
            }

            let method = Method::from_bytes(request.method().as_str().as_bytes())?;
            let mut builder = client.request(method, target);
            for (name, value) in request.headers() {
                builder = builder.header(name.as_str(), value.as_bytes());
            }

            let mut body = Vec::new();
            request
                .into_body()
                .read_to_end(&mut body)
                .await
                .map_err(|error| anyhow::anyhow!("could not read GPUI request body: {error}"))?;
            if !body.is_empty() {
                builder = builder.body(body);
            }

            let mut response = builder.send().await?;
            let status = response.status();
            let headers = response.headers().clone();
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if bytes.len().saturating_add(chunk.len()) > MAX_MEDIA_BYTES {
                    anyhow::bail!("remote image exceeds the {MAX_MEDIA_BYTES}-byte limit");
                }
                bytes.extend_from_slice(&chunk);
            }

            let mut builder = gpui::http_client::http::Response::builder().status(status.as_u16());
            for (name, value) in &headers {
                builder = builder.header(name, value);
            }
            builder
                .body(AsyncBody::from_bytes(bytes.into()))
                .map_err(Into::into)
        })
    }

    fn proxy(&self) -> Option<&gpui::http_client::Url> {
        None
    }
}

/// Shared handle used by the GPUI application.
pub type SharedHttpClient = Arc<ReqwestHttpClient>;

/// Remote media is HTTPS-only; loopback HTTP is allowed in debug builds.
fn media_url_allowed(url: &url::Url) -> bool {
    if url.scheme() == "https" {
        return true;
    }
    if !cfg!(debug_assertions) || url.scheme() != "http" {
        return false;
    }
    match url.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::http_client::AsyncBody;
    use wiremock::matchers::{method, path};

    #[test]
    fn get_fetches_bytes_and_status() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let body = runtime.block_on(async {
            let server = wiremock::MockServer::start().await;
            wiremock::Mock::given(method("GET"))
                .and(path("/asset.gif"))
                .respond_with(
                    wiremock::ResponseTemplate::new(200)
                        .insert_header("content-type", "image/gif")
                        .set_body_bytes(b"GIF89a".to_vec()),
                )
                .mount(&server)
                .await;

            let client = ReqwestHttpClient::new().expect("client");
            let mut response = client
                .get(
                    &format!("{}/asset.gif", server.uri()),
                    AsyncBody::empty(),
                    true,
                )
                .await
                .expect("response");
            assert_eq!(response.status(), gpui::http_client::StatusCode::OK);
            assert_eq!(
                response
                    .headers()
                    .get("content-type")
                    .and_then(|value| value.to_str().ok()),
                Some("image/gif")
            );
            let mut bytes = Vec::new();
            response
                .body_mut()
                .read_to_end(&mut bytes)
                .await
                .expect("body");
            bytes
        });
        assert_eq!(body, b"GIF89a");
    }

    #[test]
    fn remote_plain_http_media_is_rejected() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let result = runtime.block_on(async {
            let client = ReqwestHttpClient::new().expect("client");
            client
                .get(
                    "http://static.example.test/image.gif",
                    AsyncBody::empty(),
                    true,
                )
                .await
        });
        let error = match result {
            Ok(_) => panic!("plain remote HTTP must fail"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("HTTPS"));
    }
}
