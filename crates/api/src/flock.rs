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

//! Flock discovery and public directory search.
//!
//! A flock is only a discovery hint. This client validates the well-known
//! document, pins the advertised API origin, never follows redirects, and
//! never uses a listing's API/gateway snapshot instead of a fresh nest
//! discovery fetch.

use std::{sync::RwLock, time::Duration};

use reqwest::header::{HeaderValue, ACCEPT};
use serde::de::DeserializeOwned;
use url::Url;

use crate::{
    client::{check_success, parse_http_url, read_response},
    error::ApiError,
    protocol::flock::{FlockNestListResponse, FlockQuery, FlockWellKnown},
    validation::is_secure_or_loopback,
};

const USER_AGENT: &str = concat!("huginn-client/", env!("CARGO_PKG_VERSION"));
const SUPPORTED_FLOCK_API_MAJOR: u32 = 1;

/// A validated flock discovery result.
#[derive(Clone, Debug)]
pub struct DiscoveredFlock {
    /// The parsed well-known document.
    pub well_known: FlockWellKnown,
    /// Negotiated flock REST major.
    pub api_version: u32,
    /// Validated REST base URL.
    pub api_base: Url,
}

/// A REST client bound to one flock.
pub struct FlockClient {
    http: reqwest::Client,
    origin: Url,
    api_base: RwLock<Url>,
}

impl FlockClient {
    /// Builds a client for a user-supplied flock URL.
    pub fn new(flock_url: &str) -> Result<Self, ApiError> {
        let origin = parse_flock_url(flock_url)?;
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| ApiError::Client(error.to_string()))?;
        let default_api_base = origin
            .join("api/v1/")
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "cannot build the default flock API base URL".to_owned(),
            })?;
        Ok(Self {
            http,
            origin,
            api_base: RwLock::new(default_api_base),
        })
    }

    /// The normalized flock origin.
    pub fn origin(&self) -> &Url {
        &self.origin
    }

    /// The current flock REST base URL.
    pub fn api_base(&self) -> Result<Url, ApiError> {
        self.api_base
            .read()
            .map(|base| base.clone())
            .map_err(|_| ApiError::Client("internal state lock is poisoned".to_owned()))
    }

    /// Fetches and validates `/.well-known/huginn-flock.json`.
    pub async fn discover(&self) -> Result<DiscoveredFlock, ApiError> {
        let mut origin = self.origin.clone();
        origin.set_path("/.well-known/huginn-flock.json");
        let well_known: FlockWellKnown = self.get_json(origin).await?;
        well_known.validate()?;

        let api_base = self.validated_api_base(&well_known)?;
        let Some(api_version) = highest_supported_version(&well_known) else {
            return Err(ApiError::FlockIncompatible {
                versions: well_known
                    .api
                    .versions
                    .iter()
                    .map(|version| version.as_str().to_owned())
                    .collect(),
            });
        };
        *self
            .api_base
            .write()
            .map_err(|_| ApiError::Client("internal state lock is poisoned".to_owned()))? =
            api_base.clone();
        Ok(DiscoveredFlock {
            well_known,
            api_version,
            api_base,
        })
    }

    /// Searches public listings with one query.
    pub async fn search(&self, query: &FlockQuery) -> Result<FlockNestListResponse, ApiError> {
        query.validate()?;
        let mut url = self.api_base()?;
        url.path_segments_mut()
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "flock API base URL cannot be joined with an endpoint".to_owned(),
            })?
            .pop_if_empty()
            .push("nests");
        {
            let mut pairs = url.query_pairs_mut();
            for (name, value) in query.query_pairs() {
                pairs.append_pair(name, &value);
            }
        }
        let page: FlockNestListResponse = self.get_json(url).await?;
        page.validate()?;
        Ok(page)
    }

    fn validated_api_base(&self, well_known: &FlockWellKnown) -> Result<Url, ApiError> {
        let mut api_base = Url::parse(&well_known.api.base_url).map_err(|_| {
            ApiError::Decode("flock well-known api.base_url is not a URL".to_owned())
        })?;
        if !is_secure_or_loopback(&api_base) {
            return Err(ApiError::Decode(
                "flock well-known api.base_url is not HTTPS".to_owned(),
            ));
        }
        if normalized_origin(&api_base) != normalized_origin(&self.origin) {
            return Err(ApiError::Decode(
                "flock well-known api.base_url must use the flock origin".to_owned(),
            ));
        }
        let path = api_base.path().trim_end_matches('/');
        api_base.set_path(&format!("{path}/"));
        Ok(api_base)
    }

    async fn get_json<R: DeserializeOwned>(&self, url: Url) -> Result<R, ApiError> {
        let response = self
            .http
            .get(url)
            .header(ACCEPT, HeaderValue::from_static("application/json"))
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "flock REST response");
        let (meta, body) = read_response(response).await?;
        check_success(&meta, &body)?;
        serde_json::from_slice(&body).map_err(|error| ApiError::Decode(error.to_string()))
    }
}

/// Normalizes a user-entered flock URL to an HTTPS origin.
pub fn parse_flock_url(input: &str) -> Result<Url, ApiError> {
    let mut url = parse_http_url(input)?;
    if url.path() != "/" && !url.path().is_empty() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "use the flock root URL without a path".to_owned(),
        });
    }
    url.set_path("/");
    Ok(url)
}

fn highest_supported_version(well_known: &FlockWellKnown) -> Option<u32> {
    well_known
        .api
        .versions
        .iter()
        .filter_map(|version| version.major())
        .filter(|major| *major == SUPPORTED_FLOCK_API_MAJOR)
        .max()
}

fn normalized_origin(url: &Url) -> (&str, Option<&str>, Option<u16>) {
    (url.scheme(), url.host_str(), url.port_or_known_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use wiremock::{
        matchers::{method, path, query_param, query_param_is_missing},
        Mock, MockServer, ResponseTemplate,
    };

    fn well_known_json(base: &str) -> Value {
        json!({
            "spec_version": "1.0.0-rc.1",
            "flock": {
                "name": "Test Flock",
                "description": null,
                "public_url": base
            },
            "api": {
                "versions": ["v1"],
                "base_url": format!("{base}/api/v1")
            },
            "features": {"reports": true, "federation": false},
            "limits": {"max_tags": 10}
        })
    }

    fn listing_json() -> Value {
        json!({
            "nest_id": "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "url": "https://nest.example.test",
            "name": "Example Nest",
            "description": "A test nest.",
            "icon_url": null,
            "tags": ["gaming"],
            "spec_version": "1.0.0-rc.1",
            "public_key": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
            "api": {
                "versions": ["v1"],
                "base_url": "https://nest.example.test/api/v1"
            },
            "gateway": {
                "versions": ["1"],
                "url": "wss://nest.example.test/gateway/v1"
            },
            "features": {"voice": true},
            "status": "listed",
            "verified_at": "2026-12-08T12:00:00.000Z",
            "last_seen_at": "2026-12-08T12:15:00.000Z",
            "created_at": "2026-12-08T12:00:00.000Z",
            "updated_at": "2026-12-08T12:15:00.000Z"
        })
    }

    #[tokio::test]
    async fn discovery_and_search_use_the_advertised_base() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn-flock.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(well_known_json(&server.uri())))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nests"))
            .and(query_param("q", "void"))
            .and(query_param("tag", "gaming"))
            .and(query_param("feature", "voice"))
            .and(query_param("api_version", "v1"))
            .and(query_param("sort", "name"))
            .and(query_param("limit", "50"))
            .and(query_param_is_missing("cursor"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [listing_json()],
                "page": {"next": null, "prev": null, "has_more": false}
            })))
            .mount(&server)
            .await;

        let client = FlockClient::new(&server.uri()).expect("client");
        let discovered = client.discover().await.expect("discover");
        assert_eq!(discovered.api_version, 1);
        assert_eq!(discovered.api_base.path(), "/api/v1/");

        let query = FlockQuery::new()
            .with_text("void")
            .with_tag("gaming")
            .with_feature("voice")
            .with_api_version("v1");
        let page = client.search(&query).await.expect("search");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].name, "Example Nest");

        let requests = server.received_requests().await.expect("requests");
        let search = requests
            .iter()
            .find(|request| request.url.path() == "/api/v1/nests")
            .expect("search request");
        assert!(search.headers.get("authorization").is_none());
    }

    #[tokio::test]
    async fn incompatible_flock_versions_are_rejected() {
        let server = MockServer::start().await;
        let mut document = well_known_json(&server.uri());
        document["api"]["versions"] = json!(["v9"]);
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn-flock.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(document))
            .mount(&server)
            .await;

        let client = FlockClient::new(&server.uri()).expect("client");
        let error = client.discover().await.expect_err("incompatible");
        assert!(matches!(error, ApiError::FlockIncompatible { .. }));
    }

    #[tokio::test]
    async fn malformed_listings_are_rejected() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn-flock.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(well_known_json(&server.uri())))
            .mount(&server)
            .await;
        let mut listing = listing_json();
        listing["status"] = json!("delisted");
        Mock::given(method("GET"))
            .and(path("/api/v1/nests"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [listing],
                "page": {"next": null, "prev": null, "has_more": false}
            })))
            .mount(&server)
            .await;

        let client = FlockClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let error = client
            .search(&FlockQuery::new())
            .await
            .expect_err("invalid listing");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[test]
    fn flock_urls_must_be_secure_origins() {
        assert!(parse_flock_url("https://flock.example.test").is_ok());
        assert!(parse_flock_url("http://127.0.0.1:8081").is_ok());
        assert!(parse_flock_url("http://flock.example.test").is_err());
        assert!(parse_flock_url("https://flock.example.test/api").is_err());
        assert!(parse_flock_url("https://flock.example.test?a=1").is_err());
    }
}
