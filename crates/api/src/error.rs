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

use thiserror::Error;

/// Errors returned by the REST client and protocol decoding.
///
/// Variants deliberately carry short, non-secret context. Callers must not add
/// access tokens, private keys, or message contents to these strings.
#[derive(Debug, Error)]
pub enum ApiError {
    /// The HTTP request could not be completed.
    #[error("request transport failed: {0}")]
    Transport(String),

    /// The nest replied with a non-success status code.
    #[error("nest returned HTTP status {status}")]
    Status {
        /// HTTP status code.
        status: u16,
    },

    /// A response body could not be decoded into the expected shape.
    #[error("response decoding failed: {0}")]
    Decode(String),

    /// No mutually supported API major version exists.
    #[error("unsupported API version: {0}")]
    UnsupportedVersion(String),

    /// The request was rejected before it reached the network.
    #[error("invalid request: {0}")]
    InvalidRequest(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_error_reports_the_code() {
        let error = ApiError::Status { status: 429 };
        assert_eq!(error.to_string(), "nest returned HTTP status 429");
    }

    #[test]
    fn errors_do_not_require_debug_formatting_to_be_readable() {
        let error = ApiError::UnsupportedVersion("2.x".to_owned());
        assert!(error.to_string().contains("2.x"));
    }
}
