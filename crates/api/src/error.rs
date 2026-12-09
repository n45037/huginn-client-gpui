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

//! Typed errors for REST and protocol work.
//!
//! Errors carry only short, non-secret context. They never include access
//! tokens, refresh tokens, private keys, recovery phrases, or response bodies.

use thiserror::Error;

/// Errors returned by the REST client, version negotiation, and auth flow.
#[derive(Debug, Error)]
pub enum ApiError {
    /// The supplied nest or API URL was not acceptable.
    #[error("invalid URL: {reason}")]
    InvalidBaseUrl {
        /// Why the URL was rejected.
        reason: String,
    },

    /// The request was rejected before it reached the network.
    #[error("invalid request: {reason}")]
    InvalidRequest {
        /// Why the request was rejected.
        reason: String,
    },

    /// The HTTP client could not be constructed.
    #[error("HTTP client could not be created: {0}")]
    Client(String),

    /// The HTTP request could not be completed.
    #[error("request transport failed")]
    Transport(#[source] reqwest::Error),

    /// The nest replied with a non-success status code.
    #[error("server returned HTTP status {status}")]
    Status {
        /// HTTP status code.
        status: u16,
        /// Stable machine code when the error envelope could be decoded.
        code: Option<String>,
        /// Opaque request ID for diagnostics.
        request_id: Option<String>,
        /// Server-requested retry delay in seconds.
        retry_after: Option<u64>,
    },

    /// The response body exceeded the client's limit.
    #[error("response was too large")]
    ResponseTooLarge,

    /// A response body could not be decoded into the expected shape.
    #[error("response decoding failed: {0}")]
    Decode(String),

    /// The nest redirected the request. Authentication requests are never
    /// followed across redirects.
    #[error("nest redirected the request")]
    Redirect,

    /// No mutually supported API and gateway version exists.
    #[error("no common protocol version")]
    Incompatible {
        /// REST versions advertised by the nest.
        nest_api: Vec<String>,
        /// Gateway versions advertised by the nest.
        nest_gateway: Vec<String>,
    },

    /// No mutually supported flock API version exists.
    #[error("no common flock protocol version")]
    FlockIncompatible {
        /// REST versions advertised by the flock.
        versions: Vec<String>,
    },

    /// The public key is valid but has no account on this nest yet.
    #[error("registration is required for this key")]
    RegistrationRequired {
        /// Nest ID from the challenge response.
        nest_id: String,
    },
}

impl ApiError {
    /// HTTP status code, when the error came from a response.
    pub fn status_code(&self) -> Option<u16> {
        match self {
            Self::Status { status, .. } => Some(*status),
            Self::Redirect => Some(302),
            _ => None,
        }
    }

    /// Stable machine code from the error envelope, when present.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Status { code, .. } => code.as_deref(),
            _ => None,
        }
    }

    /// Opaque request ID, when the server supplied one.
    pub fn request_id(&self) -> Option<&str> {
        match self {
            Self::Status { request_id, .. } => request_id.as_deref(),
            _ => None,
        }
    }

    /// Server-requested retry delay in seconds.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            Self::Status { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// Whether the error code matches `code`.
    pub fn is_code(&self, code: &str) -> bool {
        self.code() == Some(code)
    }

    /// The public key has no account on this nest.
    pub fn is_not_registered(&self) -> bool {
        self.is_code("not_registered")
    }

    /// The public key already has an account on this nest.
    pub fn is_already_registered(&self) -> bool {
        self.is_code("already_registered")
    }

    /// The challenge expired or was already used.
    pub fn is_challenge_expired(&self) -> bool {
        self.is_code("challenge_expired")
    }

    /// Authentication failed or the session is no longer valid.
    pub fn is_unauthorized(&self) -> bool {
        self.status_code() == Some(401)
    }

    /// A stable, user-facing sentence that never includes untrusted server text.
    pub fn user_message(&self) -> String {
        match self {
            Self::InvalidBaseUrl { .. } => {
                "Enter a valid URL, such as https://nest.example.".to_owned()
            }
            Self::InvalidRequest { .. } => "Check the values you entered.".to_owned(),
            Self::Client(_) => "The client could not start its network stack.".to_owned(),
            Self::Transport(_) => {
                "Could not reach the server. Check the URL and your connection.".to_owned()
            }
            Self::Status { status, code, .. } => match code.as_deref() {
                Some("not_registered") => {
                    "This identity does not have an account on that nest yet.".to_owned()
                }
                Some("already_registered") => {
                    "This identity already has an account on that nest. Sign in instead.".to_owned()
                }
                Some("username_taken") => {
                    "That username is already in use on this nest.".to_owned()
                }
                Some("registration_closed") => {
                    "This nest does not allow new accounts without an invite.".to_owned()
                }
                Some("invalid_invite") => "That invite code is not valid.".to_owned(),
                Some("challenge_expired") => "The login challenge expired. Try again.".to_owned(),
                Some("invalid_signature") => "The nest rejected the identity signature.".to_owned(),
                Some("token_expired" | "token_revoked") => {
                    "Your session expired. Sign in again.".to_owned()
                }
                Some("forbidden") => "This server refused the request.".to_owned(),
                Some("rate_limited") => {
                    "The server is rate limiting requests. Wait a moment and try again.".to_owned()
                }
                Some("not_found") => "The server did not find that resource.".to_owned(),
                Some("invalid_request") => "The server rejected the request.".to_owned(),
                _ => format!("The server rejected the request (HTTP {status})."),
            },
            Self::FlockIncompatible { .. } => {
                "This flock and this client do not share a supported API version.".to_owned()
            }
            Self::ResponseTooLarge | Self::Decode(_) => {
                "The server returned an unexpected response.".to_owned()
            }
            Self::Redirect => {
                "The server redirected the request. Use its canonical https URL.".to_owned()
            }
            Self::Incompatible { .. } => {
                "This nest and this client do not share a supported protocol version.".to_owned()
            }
            Self::RegistrationRequired { .. } => {
                "This identity is new here. Choose a username to register.".to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_error_reports_the_code() {
        let error = ApiError::Status {
            status: 429,
            code: Some("rate_limited".to_owned()),
            request_id: Some("req-1".to_owned()),
            retry_after: Some(7),
        };
        assert_eq!(error.status_code(), Some(429));
        assert_eq!(error.code(), Some("rate_limited"));
        assert_eq!(error.request_id(), Some("req-1"));
        assert_eq!(error.retry_after(), Some(7));
        assert!(error.user_message().contains("rate limiting"));
    }

    #[test]
    fn auth_codes_have_helpers() {
        let not_registered = ApiError::Status {
            status: 404,
            code: Some("not_registered".to_owned()),
            request_id: None,
            retry_after: None,
        };
        assert!(not_registered.is_not_registered());
        assert!(!not_registered.is_already_registered());

        let already = ApiError::Status {
            status: 409,
            code: Some("already_registered".to_owned()),
            request_id: None,
            retry_after: None,
        };
        assert!(already.is_already_registered());
        assert!(already.user_message().contains("already has an account"));
    }

    #[test]
    fn errors_do_not_require_debug_formatting_to_be_readable() {
        let error = ApiError::Incompatible {
            nest_api: vec!["v9".to_owned()],
            nest_gateway: vec!["9".to_owned()],
        };
        assert!(error.to_string().contains("no common protocol version"));
        assert!(error
            .user_message()
            .contains("do not share a supported protocol version"));
    }

    #[test]
    fn untrusted_codes_fall_back_to_the_status_message() {
        let error = ApiError::Status {
            status: 418,
            code: Some("made_up".to_owned()),
            request_id: None,
            retry_after: None,
        };
        assert_eq!(
            error.user_message(),
            "The server rejected the request (HTTP 418)."
        );
    }
}
