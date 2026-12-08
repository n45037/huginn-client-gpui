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

//! REST client for nest discovery and authentication.
//!
//! The client validates every untrusted value that participates in signing,
//! URL selection, or credential handling. It never follows redirects, never
//! disables TLS verification, and never includes response bodies or tokens in
//! errors.

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use reqwest::{
    header::{HeaderMap, ACCEPT, RETRY_AFTER},
    Response, StatusCode,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::{
    error::ApiError,
    protocol::{
        auth::{
            ChallengeRequest, ChallengeResponse, LogoutRequest, RefreshRequest, RegisterRequest,
            RegistrationProfile, TokenPair, VerifyRequest,
        },
        well_known::WellKnown,
    },
    validation::{
        is_challenge, is_error_code, is_request_id, is_secure_or_loopback,
        is_secure_websocket_or_loopback,
    },
    version::{negotiate, NegotiatedVersions},
};
use huginn_identity::{PublicKey, Signature};

const USER_AGENT: &str = concat!("huginn-client/", env!("CARGO_PKG_VERSION"));
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_RETRY_AFTER_SECONDS: u64 = 7 * 24 * 60 * 60;

/// A validated discovery result for one nest.
#[derive(Clone, Debug)]
pub struct DiscoveredNest {
    /// The parsed well-known document.
    pub well_known: WellKnown,
    /// The negotiated REST and gateway versions.
    pub versions: NegotiatedVersions,
    /// The validated REST base URL.
    pub api_base: Url,
    /// The validated gateway URL.
    pub gateway_url: Url,
}

/// A REST client bound to one nest.
pub struct NestClient {
    http: reqwest::Client,
    origin: Url,
    api_base: Arc<RwLock<Url>>,
}

impl NestClient {
    /// Builds a client for a user-supplied nest URL.
    pub fn new(nest_url: &str) -> Result<Self, ApiError> {
        let origin = parse_nest_url(nest_url)?;
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| ApiError::Client(error.to_string()))?;
        let default_api_base = parse_api_base_url(origin.as_str())?
            .join("api/v1/")
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "cannot build the default API base URL".to_owned(),
            })?;
        Ok(Self {
            http,
            api_base: Arc::new(RwLock::new(default_api_base)),
            origin,
        })
    }

    /// The URL the user entered, normalized to an origin.
    pub fn base_url(&self) -> &Url {
        &self.origin
    }

    /// The current REST base URL after discovery.
    pub fn api_base(&self) -> Result<Url, ApiError> {
        self.api_base
            .read()
            .map(|base| base.clone())
            .map_err(|_| ApiError::Client("internal state lock is poisoned".to_owned()))
    }

    /// Fetches and validates `/.well-known/huginn`.
    pub async fn fetch_well_known(&self) -> Result<WellKnown, ApiError> {
        let mut origin = self.origin.clone();
        origin.set_path("/");
        origin.set_query(None);
        origin.set_fragment(None);
        let url = origin
            .join("/.well-known/huginn")
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "cannot build the well-known URL".to_owned(),
            })?;

        let response = self
            .http
            .get(url)
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(ApiError::Transport)?;
        let document: WellKnown = self.decode(response).await?;
        document.validate()?;
        Ok(document)
    }

    /// Fetches discovery metadata and negotiates versions.
    pub async fn discover(&self) -> Result<DiscoveredNest, ApiError> {
        let well_known = self.fetch_well_known().await?;
        let versions = negotiate(&well_known)?;
        let api_base = parse_api_base_url(&well_known.api.base_url)
            .map_err(|error| decode_url_error("api.base_url", error))?;
        let gateway_url = parse_gateway_url(&well_known.gateway.url)
            .map_err(|error| decode_url_error("gateway.url", error))?;
        let public_url = Url::parse(&well_known.nest.public_url)
            .map_err(|_| ApiError::Decode("well-known nest.public_url is not a URL".to_owned()))?;

        // The user-entered origin is the trust anchor. A document served by one
        // origin must not redirect credential-bearing auth or gateway traffic to
        // a different origin, or it could relay one identity to another nest.
        ensure_same_origin("nest.public_url", &public_url, &self.origin)?;
        ensure_same_origin("api.base_url", &api_base, &self.origin)?;
        ensure_same_origin("gateway.url", &gateway_url, &self.origin)?;

        let mut current = self
            .api_base
            .write()
            .map_err(|_| ApiError::Client("internal state lock is poisoned".to_owned()))?;
        *current = api_base.clone();

        Ok(DiscoveredNest {
            well_known,
            versions,
            api_base,
            gateway_url,
        })
    }

    /// Requests a single-use challenge for a public key.
    pub async fn request_challenge(
        &self,
        public_key: &PublicKey,
    ) -> Result<ChallengeResponse, ApiError> {
        let encoded = public_key.to_base64url();
        let response: ChallengeResponse = self
            .post_json(
                self.endpoint("auth/challenge")?,
                &ChallengeRequest {
                    public_key: &encoded,
                },
            )
            .await?;
        response.validate()?;
        Ok(response)
    }

    /// Verifies a challenge signature and returns a rotating token pair.
    pub async fn verify(
        &self,
        public_key: &PublicKey,
        challenge: &ChallengeResponse,
        signature: &Signature,
    ) -> Result<TokenPair, ApiError> {
        let public_key = public_key.to_base64url();
        let signature = signature.to_base64url();
        let tokens: TokenPair = self
            .post_json(
                self.endpoint("auth/verify")?,
                &VerifyRequest {
                    public_key: &public_key,
                    challenge: &challenge.challenge,
                    signature: &signature,
                },
            )
            .await?;
        tokens.validate()?;
        Ok(tokens)
    }

    /// Registers a new account and returns a rotating token pair.
    pub async fn register(
        &self,
        public_key: &PublicKey,
        challenge: &ChallengeResponse,
        signature: &Signature,
        profile: &RegistrationProfile,
    ) -> Result<TokenPair, ApiError> {
        let profile = profile.clone().normalized();
        profile.validate()?;
        let public_key = public_key.to_base64url();
        let signature = signature.to_base64url();
        let tokens: TokenPair = self
            .post_json(
                self.endpoint("auth/register")?,
                &RegisterRequest {
                    public_key: &public_key,
                    challenge: &challenge.challenge,
                    signature: &signature,
                    username: &profile.username,
                    display_name: profile.display_name.as_deref(),
                    invite_code: profile.invite_code.as_deref(),
                },
            )
            .await?;
        tokens.validate()?;
        Ok(tokens)
    }

    /// Rotates a refresh token.
    pub async fn refresh(&self, refresh_token: &str) -> Result<TokenPair, ApiError> {
        if !(16..=4096).contains(&refresh_token.len()) {
            return Err(ApiError::InvalidRequest {
                reason: "refresh token has an invalid length".to_owned(),
            });
        }
        let tokens: TokenPair = self
            .post_json(
                self.endpoint("auth/refresh")?,
                &RefreshRequest { refresh_token },
            )
            .await?;
        tokens.validate()?;
        Ok(tokens)
    }

    /// Revokes a refresh token. Callers must clear local tokens regardless of
    /// the result.
    pub async fn logout(&self, refresh_token: &str) -> Result<(), ApiError> {
        if !(16..=4096).contains(&refresh_token.len()) {
            return Err(ApiError::InvalidRequest {
                reason: "refresh token has an invalid length".to_owned(),
            });
        }
        let response = self
            .http
            .post(self.endpoint("auth/logout")?)
            .json(&LogoutRequest { refresh_token })
            .send()
            .await
            .map_err(ApiError::Transport)?;
        self.expect_success(response).await
    }

    fn endpoint(&self, relative: &str) -> Result<Url, ApiError> {
        self.api_base()?
            .join(relative)
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "API base URL cannot be joined with an endpoint".to_owned(),
            })
    }

    async fn post_json<B, R>(&self, url: Url, body: &B) -> Result<R, ApiError>
    where
        B: Serialize + ?Sized,
        R: DeserializeOwned,
    {
        let response = self
            .http
            .post(url)
            .header(ACCEPT, "application/json")
            .json(body)
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.decode(response).await
    }

    async fn decode<R: DeserializeOwned>(&self, response: Response) -> Result<R, ApiError> {
        let (meta, body) = read_response(response).await?;
        check_success(&meta, &body)?;
        serde_json::from_slice(&body).map_err(|error| ApiError::Decode(error.to_string()))
    }

    async fn expect_success(&self, response: Response) -> Result<(), ApiError> {
        let (meta, body) = read_response(response).await?;
        check_success(&meta, &body)
    }
}

struct ResponseMeta {
    status: StatusCode,
    request_id: Option<String>,
    retry_after: Option<u64>,
}

async fn read_response(mut response: Response) -> Result<(ResponseMeta, Vec<u8>), ApiError> {
    let status = response.status();
    let request_id = header_request_id(response.headers());
    let retry_after = header_retry_after(response.headers());

    if let Some(length) = response.content_length() {
        if length > MAX_RESPONSE_BYTES as u64 {
            return Err(ApiError::ResponseTooLarge);
        }
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(ApiError::Transport)? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(ApiError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }

    Ok((
        ResponseMeta {
            status,
            request_id,
            retry_after,
        },
        body,
    ))
}

fn check_success(meta: &ResponseMeta, body: &[u8]) -> Result<(), ApiError> {
    if meta.status.is_redirection() {
        return Err(ApiError::Redirect);
    }
    if meta.status.is_success() {
        return Ok(());
    }

    let (code, request_id, retry_after) =
        parse_error_envelope(body, meta.request_id.clone(), meta.retry_after);
    tracing::debug!(
        status = meta.status.as_u16(),
        code = code.as_deref().unwrap_or("-"),
        request_id = request_id.as_deref().unwrap_or("-"),
        "nest REST error"
    );
    Err(ApiError::Status {
        status: meta.status.as_u16(),
        code,
        request_id,
        retry_after,
    })
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    #[serde(default)]
    details: Option<Value>,
    #[serde(default)]
    request_id: Option<String>,
}

fn parse_error_envelope(
    body: &[u8],
    header_request_id: Option<String>,
    header_retry_after: Option<u64>,
) -> (Option<String>, Option<String>, Option<u64>) {
    let Ok(envelope) = serde_json::from_slice::<ErrorEnvelope>(body) else {
        return (None, header_request_id, header_retry_after);
    };

    let code = is_error_code(&envelope.error.code).then_some(envelope.error.code);
    let request_id = envelope
        .error
        .request_id
        .filter(|value| is_request_id(value))
        .or(header_request_id);
    let retry_after = header_retry_after.or_else(|| {
        envelope
            .error
            .details
            .as_ref()
            .and_then(|details| details.get("retry_after"))
            .and_then(Value::as_u64)
            .map(|seconds| seconds.min(MAX_RETRY_AFTER_SECONDS))
    });

    (code, request_id, retry_after)
}

fn header_request_id(headers: &HeaderMap) -> Option<String> {
    let value = headers.get("x-request-id")?.to_str().ok()?.trim();
    is_request_id(value).then(|| value.to_owned())
}

fn header_retry_after(headers: &HeaderMap) -> Option<u64> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    value
        .parse::<u64>()
        .ok()
        .map(|seconds| seconds.min(MAX_RETRY_AFTER_SECONDS))
}

/// Normalizes a user-entered nest URL to an HTTPS origin.
///
/// Plain HTTP is accepted only for loopback development addresses. A path,
/// query, fragment, or embedded credentials are rejected.
pub fn parse_nest_url(input: &str) -> Result<Url, ApiError> {
    let mut url = parse_http_url(input)?;
    if url.path() != "/" && !url.path().is_empty() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "use the nest root URL without a path".to_owned(),
        });
    }
    url.set_path("/");
    Ok(url)
}

/// Validates a REST base URL and keeps a trailing slash for relative joins.
pub fn parse_api_base_url(input: &str) -> Result<Url, ApiError> {
    let mut url = parse_http_url(input)?;
    let path = url.path().trim_end_matches('/');
    url.set_path(&format!("{path}/"));
    Ok(url)
}

/// Validates a gateway URL.
pub fn parse_gateway_url(input: &str) -> Result<Url, ApiError> {
    let url = Url::parse(input.trim()).map_err(|_| ApiError::InvalidBaseUrl {
        reason: "gateway URL is not a valid URL".to_owned(),
    })?;
    if url.host().is_none() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL has no host".to_owned(),
        });
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL must not contain credentials".to_owned(),
        });
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL must not contain a query or fragment".to_owned(),
        });
    }
    if !is_secure_websocket_or_loopback(&url) {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL must use wss or loopback ws".to_owned(),
        });
    }
    Ok(url)
}

fn parse_http_url(input: &str) -> Result<Url, ApiError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL is empty".to_owned(),
        });
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let url = Url::parse(&candidate).map_err(|_| ApiError::InvalidBaseUrl {
        reason: "URL is malformed".to_owned(),
    })?;

    if url.host().is_none() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL has no host".to_owned(),
        });
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must not contain credentials".to_owned(),
        });
    }
    if url.query().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must not contain a query".to_owned(),
        });
    }
    if url.fragment().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must not contain a fragment".to_owned(),
        });
    }
    if !is_secure_or_loopback(&url) {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must use https (http is allowed only on loopback)".to_owned(),
        });
    }
    Ok(url)
}

fn ensure_same_origin(label: &str, url: &Url, origin: &Url) -> Result<(), ApiError> {
    if normalized_origin(url) == normalized_origin(origin) {
        Ok(())
    } else {
        Err(ApiError::Decode(format!(
            "well-known {label} must use the connected nest origin"
        )))
    }
}

fn normalized_origin(url: &Url) -> (&str, Option<&str>, Option<u16>) {
    // WebSocket schemes share the host and port of their HTTP counterpart.
    let scheme = match url.scheme() {
        "ws" => "http",
        "wss" => "https",
        other => other,
    };
    (scheme, url.host_str(), url.port_or_known_default())
}

fn decode_url_error(field: &str, error: ApiError) -> ApiError {
    match error {
        ApiError::InvalidBaseUrl { reason } => {
            ApiError::Decode(format!("well-known {field} is invalid: {reason}"))
        }
        other => other,
    }
}

/// Validates a raw challenge value. Exposed for tests and callers that cache a
/// challenge across an async boundary.
pub fn validate_challenge_value(value: &str) -> bool {
    is_challenge(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::auth::TokenPair;
    use huginn_identity::Identity;
    use serde_json::json;
    use wiremock::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };

    const NEST_ID: &str = "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const USER_ID: &str = "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const CHALLENGE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn well_known_json(base: &str, api_versions: &[&str]) -> Value {
        let gateway_base = base.replacen("http", "ws", 1);
        json!({
            "spec_version": "1.0.0-rc.1",
            "nest": {
                "id": NEST_ID,
                "name": "Test Nest",
                "description": null,
                "icon_url": null,
                "public_url": base
            },
            "api": {
                "versions": api_versions,
                "base_url": format!("{base}/api/v1")
            },
            "gateway": {
                "versions": ["1"],
                "url": format!("{gateway_base}/gateway")
            },
            "features": {"text": true},
            "future_field": "ignored"
        })
    }

    fn token_json() -> Value {
        json!({
            "token_type": "Bearer",
            "access_token": "a".repeat(32),
            "access_expires_at": "2026-12-08T12:15:00.000Z",
            "refresh_token": "r".repeat(32),
            "refresh_expires_at": "2027-01-07T12:00:00.000Z",
            "user": {
                "id": USER_ID,
                "display_name": "Ada",
                "avatar_url": null,
                "created_at": "2026-12-08T12:00:00.000Z"
            }
        })
    }

    async fn mock_well_known(server: &MockServer, api_versions: &[&str]) {
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .and(header("accept", "application/json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(well_known_json(&server.uri(), api_versions)),
            )
            .mount(server)
            .await;
    }

    async fn mock_challenge(server: &MockServer) {
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/challenge"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "nest_id": NEST_ID,
                "challenge": CHALLENGE,
                "expires_at": "2099-01-01T00:00:00.000Z"
            })))
            .mount(server)
            .await;
    }

    async fn mock_tokens(server: &MockServer, route: &str, status: u16) {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(status).set_body_json(token_json()))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn discovery_selects_versions_and_api_base() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        let client = NestClient::new(&server.uri()).expect("client");
        let discovered = client.discover().await.expect("discover");
        assert_eq!(discovered.versions.api, 1);
        assert_eq!(discovered.versions.gateway, 1);
        assert_eq!(discovered.well_known.nest.id, NEST_ID);
        assert_eq!(discovered.api_base.path(), "/api/v1/");
    }

    #[tokio::test]
    async fn incompatible_versions_fail_without_an_auth_attempt() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v9"]).await;
        let client = NestClient::new(&server.uri()).expect("client");
        let error = client.discover().await.expect_err("incompatible");
        assert!(matches!(error, ApiError::Incompatible { .. }));
    }

    #[tokio::test]
    async fn cross_origin_api_base_is_rejected() {
        let server = MockServer::start().await;
        let mut document = well_known_json(&server.uri(), &["v1"]);
        document["api"]["base_url"] = json!("https://other.example.test/api/v1");
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .respond_with(ResponseTemplate::new(200).set_body_json(document))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let error = client.discover().await.expect_err("cross-origin API");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[tokio::test]
    async fn cross_origin_public_url_is_rejected() {
        let server = MockServer::start().await;
        let mut document = well_known_json(&server.uri(), &["v1"]);
        document["nest"]["public_url"] = json!("https://other.example.test");
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .respond_with(ResponseTemplate::new(200).set_body_json(document))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let error = client
            .discover()
            .await
            .expect_err("cross-origin public URL");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[tokio::test]
    async fn challenge_and_verify_use_the_canonical_signature() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_challenge(&server).await;
        mock_tokens(&server, "/api/v1/auth/verify", 200).await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let challenge = client
            .request_challenge(&identity.public_key())
            .await
            .expect("challenge");
        let signature = identity.sign_auth_challenge(&challenge.nest_id, &challenge.challenge);
        let tokens = client
            .verify(&identity.public_key(), &challenge, &signature)
            .await
            .expect("verify");
        assert_eq!(tokens.user.id, USER_ID);

        let requests = server.received_requests().await.expect("requests");
        let verify = requests
            .iter()
            .find(|request| request.url.path() == "/api/v1/auth/verify")
            .expect("verify request");
        let body: Value = serde_json::from_slice(&verify.body).expect("json body");
        assert_eq!(body["public_key"], identity.public_key().to_base64url());
        assert_eq!(body["challenge"], CHALLENGE);
        assert_eq!(body["signature"], signature.to_base64url());
    }

    #[tokio::test]
    async fn auth_session_registers_after_not_registered() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_challenge(&server).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/verify"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "error": {
                    "code": "not_registered",
                    "message": "unknown key",
                    "details": null,
                    "request_id": "req-1"
                }
            })))
            .mount(&server)
            .await;
        mock_tokens(&server, "/api/v1/auth/register", 201).await;

        let client = NestClient::new(&server.uri()).expect("client");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let profile = RegistrationProfile::new("ada").with_display_name("Ada");
        let session = crate::session::AuthSession::authenticate(&client, &identity, Some(&profile))
            .await
            .expect("register");
        assert_eq!(session.tokens.user.id, USER_ID);
    }

    #[tokio::test]
    async fn auth_session_requires_a_profile_for_a_new_key() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_challenge(&server).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/verify"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "error": {
                    "code": "not_registered",
                    "message": "unknown key",
                    "details": null,
                    "request_id": "req-1"
                }
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let error = crate::session::AuthSession::authenticate(&client, &identity, None)
            .await
            .expect_err("registration required");
        assert!(matches!(error, ApiError::RegistrationRequired { .. }));
    }

    #[tokio::test]
    async fn error_envelope_and_retry_after_are_preserved() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/challenge"))
            .respond_with(
                ResponseTemplate::new(429)
                    .insert_header("Retry-After", "7")
                    .set_body_json(json!({
                        "error": {
                            "code": "rate_limited",
                            "message": "slow down",
                            "details": {"retry_after": 3},
                            "request_id": "req-42"
                        }
                    })),
            )
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let error = client
            .request_challenge(&identity.public_key())
            .await
            .expect_err("rate limited");
        assert_eq!(error.status_code(), Some(429));
        assert_eq!(error.code(), Some("rate_limited"));
        assert_eq!(error.request_id(), Some("req-42"));
        assert_eq!(error.retry_after(), Some(7));
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .respond_with(ResponseTemplate::new(302).insert_header("Location", "/elsewhere"))
            .mount(&server)
            .await;
        let client = NestClient::new(&server.uri()).expect("client");
        let error = client.fetch_well_known().await.expect_err("redirect");
        assert!(matches!(error, ApiError::Redirect));
    }

    #[tokio::test]
    async fn refresh_rotates_tokens() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_tokens(&server, "/api/v1/auth/refresh", 200).await;
        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let tokens = client.refresh(&"r".repeat(32)).await.expect("refresh");
        assert_eq!(tokens.user.id, USER_ID);
    }

    #[test]
    fn nest_urls_are_normalized_and_validated() {
        assert_eq!(
            parse_nest_url("nest.example.test")
                .expect("normalize")
                .as_str(),
            "https://nest.example.test/"
        );
        assert!(parse_nest_url("http://127.0.0.1:8080").is_ok());
        assert!(parse_nest_url("http://nest.example.test").is_err());
        assert!(parse_nest_url("https://nest.example.test/some/path").is_err());
        assert!(parse_nest_url("https://user:pass@nest.example.test").is_err());
        assert!(parse_nest_url("https://nest.example.test?x=1").is_err());
        assert!(parse_nest_url("ftp://nest.example.test").is_err());
    }

    #[test]
    fn api_base_urls_keep_a_trailing_slash() {
        let url = parse_api_base_url("https://nest.example.test/api/v1").expect("api base");
        assert_eq!(url.as_str(), "https://nest.example.test/api/v1/");
    }

    #[test]
    fn gateway_urls_must_be_secure() {
        assert!(parse_gateway_url("wss://nest.example.test/gateway").is_ok());
        assert!(parse_gateway_url("ws://127.0.0.1:8080/gateway").is_ok());
        assert!(parse_gateway_url("ws://nest.example.test/gateway").is_err());
        assert!(parse_gateway_url("https://nest.example.test").is_err());
    }

    #[tokio::test]
    async fn token_pair_fields_round_trip_from_the_wire() {
        let tokens: TokenPair = serde_json::from_value(token_json()).expect("tokens");
        assert!(tokens.validate().is_ok());
        assert_eq!(tokens.user.display_name, "Ada");
    }
}
