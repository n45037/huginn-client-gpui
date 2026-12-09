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

//! HTTP client for the supported GIF providers.
//!
//! All requests are made directly from the client. The nest is never involved,
//! provider media is never downloaded here, and the API key is never logged.

use std::fmt;
use std::time::Duration;

use reqwest::{header::RETRY_AFTER, Client, Response, StatusCode};
use url::Url;

use crate::{
    error::GifError,
    giphy, klipy,
    model::{GifPage, GifProvider, GifRequest},
};

const KLIPY_BASE: &str = "https://api.klipy.com";
const GIPHY_BASE: &str = "https://api.giphy.com";
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A configured GIF provider client.
pub struct GifClient {
    provider: GifProvider,
    api_key: String,
    content_filter: Option<String>,
    rating: Option<String>,
    http: Client,
    base_url: String,
}

impl fmt::Debug for GifClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GifClient")
            .field("provider", &self.provider)
            .field("api_key", &"<redacted>")
            .field("content_filter", &self.content_filter)
            .field("rating", &self.rating)
            .finish_non_exhaustive()
    }
}

impl GifClient {
    /// Builds a client for one provider.
    ///
    /// An empty key is kept so the first fetch returns [`GifError::MissingKey`]
    /// and the picker can show setup instructions.
    pub fn new(provider: GifProvider, api_key: impl Into<String>) -> Self {
        let base_url = match provider {
            GifProvider::Klipy => KLIPY_BASE,
            GifProvider::Giphy => GIPHY_BASE,
        };
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect("static reqwest configuration is valid");
        Self {
            provider,
            api_key: api_key.into(),
            content_filter: None,
            rating: None,
            http,
            base_url: base_url.to_owned(),
        }
    }

    /// Sets the provider content filters.
    pub fn with_filters(mut self, content_filter: Option<String>, rating: Option<String>) -> Self {
        self.content_filter = content_filter.filter(|value| !value.trim().is_empty());
        self.rating = rating.filter(|value| !value.trim().is_empty());
        self
    }

    /// The configured provider.
    pub fn provider(&self) -> GifProvider {
        self.provider
    }

    /// Overrides the provider origin in tests.
    #[cfg(test)]
    pub(crate) fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Fetches one trending or search page.
    pub async fn fetch(&self, request: &GifRequest) -> Result<GifPage, GifError> {
        request.validate()?;
        if self.api_key.is_empty() {
            return Err(GifError::MissingKey);
        }
        if !self.provider.key_is_valid(&self.api_key) {
            return Err(GifError::InvalidRequest("GIF provider key is invalid"));
        }

        let url = self.url(request)?;
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|_| GifError::Network)?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(GifError::Unauthorized);
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(GifError::RateLimited {
                retry_after_seconds: retry_after_seconds(&response),
            });
        }
        if status.is_server_error() {
            return Err(GifError::Unavailable);
        }
        if !status.is_success() {
            return Err(GifError::InvalidResponse);
        }

        let body = read_capped(response).await?;
        match self.provider {
            GifProvider::Klipy => klipy::parse(&body),
            GifProvider::Giphy => giphy::parse(&body, request),
        }
    }

    fn url(&self, request: &GifRequest) -> Result<Url, GifError> {
        let base = self.base_url.trim_end_matches('/');
        let mut url = match self.provider {
            GifProvider::Klipy => Url::parse(&format!(
                "{base}/api/v1/{}/gifs/{}",
                self.api_key,
                request.kind().path()
            )),
            GifProvider::Giphy => Url::parse(&format!("{base}/v1/gifs/{}", request.kind().path())),
        }
        .map_err(|_| GifError::Network)?;

        {
            let mut query = url.query_pairs_mut();
            match self.provider {
                GifProvider::Klipy => {
                    query
                        .append_pair("page", request.cursor().unwrap_or("1"))
                        .append_pair("per_page", &request.limit().to_string());
                    if !request.query().trim().is_empty() {
                        query.append_pair("q", request.query().trim());
                    }
                    if let Some(filter) = &self.content_filter {
                        query.append_pair("content_filter", filter.trim());
                    }
                }
                GifProvider::Giphy => {
                    query
                        .append_pair("api_key", &self.api_key)
                        .append_pair("limit", &request.limit().to_string())
                        .append_pair("offset", request.cursor().unwrap_or("0"))
                        .append_pair("lang", "en");
                    if !request.query().trim().is_empty() {
                        query.append_pair("q", request.query().trim());
                    }
                    if let Some(rating) = &self.rating {
                        query.append_pair("rating", rating.trim());
                    }
                }
            }
        }
        Ok(url)
    }
}

fn retry_after_seconds(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

async fn read_capped(mut response: Response) -> Result<Vec<u8>, GifError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(GifError::InvalidResponse);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| GifError::Network)? {
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(GifError::InvalidResponse);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        matchers::{method, path, query_param},
        Mock, MockServer, ResponseTemplate,
    };

    fn klipy_body() -> serde_json::Value {
        json!({
            "data": {
                "current_page": 1,
                "has_next": true,
                "data": [{
                    "id": 1,
                    "title": "Hello",
                    "file": {
                        "md": {
                            "gif": {
                                "url": "https://static.klipy.example.test/hello.gif",
                                "width": 320,
                                "height": 180
                            },
                            "jpg": {
                                "url": "https://static.klipy.example.test/hello.jpg",
                                "width": 320,
                                "height": 180
                            }
                        }
                    }
                }]
            }
        })
    }

    fn giphy_body() -> serde_json::Value {
        json!({
            "data": [{
                "id": "g1",
                "title": "Hi",
                "rating": "pg",
                "images": {
                    "downsized": {
                        "url": "https://media.giphy.example.test/hi.gif",
                        "width": "320",
                        "height": "180"
                    },
                    "fixed_height_still": {
                        "url": "https://media.giphy.example.test/hi.jpg",
                        "width": "200",
                        "height": "112"
                    }
                }
            }],
            "pagination": { "total_count": 50, "count": 1, "offset": 24 }
        })
    }

    #[tokio::test]
    async fn klipy_search_builds_the_native_path_and_query() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/test-key/gifs/search"))
            .and(query_param("q", "hello"))
            .and(query_param("page", "2"))
            .and(query_param("per_page", "24"))
            .and(query_param("content_filter", "medium"))
            .respond_with(ResponseTemplate::new(200).set_body_json(klipy_body()))
            .expect(1)
            .mount(&server)
            .await;

        let client = GifClient::new(GifProvider::Klipy, "test-key")
            .with_filters(Some("medium".to_owned()), None)
            .with_base_url(server.uri());
        let page = client
            .fetch(&GifRequest::search("hello").with_cursor("2"))
            .await
            .expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.next.as_deref(), Some("2"));
    }

    #[tokio::test]
    async fn missing_keys_fail_before_any_request() {
        let server = MockServer::start().await;
        let client = GifClient::new(GifProvider::Klipy, "").with_base_url(server.uri());
        assert_eq!(
            client.fetch(&GifRequest::trending()).await,
            Err(GifError::MissingKey)
        );
        assert!(server
            .received_requests()
            .await
            .expect("requests")
            .is_empty());
    }

    #[tokio::test]
    async fn rate_limits_and_server_errors_are_typed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/test-key/gifs/trending"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "30"))
            .mount(&server)
            .await;
        let client = GifClient::new(GifProvider::Klipy, "test-key").with_base_url(server.uri());
        assert_eq!(
            client.fetch(&GifRequest::trending()).await,
            Err(GifError::RateLimited {
                retry_after_seconds: Some(30)
            })
        );

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/test-key/gifs/trending"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let client = GifClient::new(GifProvider::Klipy, "test-key").with_base_url(server.uri());
        assert_eq!(
            client.fetch(&GifRequest::trending()).await,
            Err(GifError::Unavailable)
        );
    }

    #[tokio::test]
    async fn unauthorized_and_malformed_responses_are_typed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/gifs/search"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        let client = GifClient::new(GifProvider::Giphy, "key").with_base_url(server.uri());
        assert_eq!(
            client.fetch(&GifRequest::search("hello")).await,
            Err(GifError::Unauthorized)
        );

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/gifs/search"))
            .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
            .mount(&server)
            .await;
        let client = GifClient::new(GifProvider::Giphy, "key").with_base_url(server.uri());
        assert_eq!(
            client.fetch(&GifRequest::search("hello")).await,
            Err(GifError::InvalidResponse)
        );
    }

    #[tokio::test]
    async fn giphy_search_builds_the_native_query_and_parses_pages() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/gifs/search"))
            .and(query_param("api_key", "test-key"))
            .and(query_param("q", "hello"))
            .and(query_param("limit", "24"))
            .and(query_param("offset", "24"))
            .and(query_param("rating", "pg-13"))
            .respond_with(ResponseTemplate::new(200).set_body_json(giphy_body()))
            .expect(1)
            .mount(&server)
            .await;
        let client = GifClient::new(GifProvider::Giphy, "test-key")
            .with_filters(None, Some("pg-13".to_owned()))
            .with_base_url(server.uri());
        let page = client
            .fetch(&GifRequest::search("hello").with_cursor("24"))
            .await
            .expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.next.as_deref(), Some("25"));
    }

    #[tokio::test]
    async fn oversized_bodies_are_rejected() {
        let server = MockServer::start().await;
        let body = "x".repeat(MAX_RESPONSE_BYTES + 1);
        Mock::given(method("GET"))
            .and(path("/v1/gifs/trending"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
        let client = GifClient::new(GifProvider::Giphy, "key").with_base_url(server.uri());
        assert_eq!(
            client.fetch(&GifRequest::trending()).await,
            Err(GifError::InvalidResponse)
        );
    }

    #[test]
    fn debug_output_redacts_the_api_key() {
        let client = GifClient::new(GifProvider::Klipy, "super-secret-key");
        let debug = format!("{client:?}");
        assert!(!debug.contains("super-secret-key"));
        assert!(debug.contains("<redacted>"));
    }
}
