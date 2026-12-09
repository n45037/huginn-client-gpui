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

//! Safe, user-presentable GIF provider errors.
//!
//! Errors never include a request URL, an API key, or a provider response body.

use thiserror::Error;

/// A GIF provider failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum GifError {
    /// No API key is configured.
    #[error("no GIF provider API key is configured")]
    MissingKey,
    /// The provider rejected the API key.
    #[error("the GIF provider rejected the API key")]
    Unauthorized,
    /// The provider is rate limiting the client.
    #[error("the GIF provider is rate limiting requests")]
    RateLimited {
        /// Seconds from `Retry-After`, when the provider sent it.
        retry_after_seconds: Option<u64>,
    },
    /// The provider is unavailable or returned a server error.
    #[error("the GIF provider is unavailable")]
    Unavailable,
    /// The provider response did not match the expected shape.
    #[error("the GIF provider returned an unexpected response")]
    InvalidResponse,
    /// The request could not be sent or the response could not be read.
    #[error("the GIF provider could not be reached")]
    Network,
    /// The local request was invalid before any network call.
    #[error("the GIF request is invalid: {0}")]
    InvalidRequest(&'static str),
}

impl GifError {
    /// A safe message for the picker.
    pub fn user_message(&self) -> String {
        match self {
            Self::MissingKey => "Add a GIF provider API key under [gif] in config.toml.".to_owned(),
            Self::Unauthorized => {
                "The GIF provider rejected the API key. Check [gif] api_key.".to_owned()
            }
            Self::RateLimited {
                retry_after_seconds: Some(seconds),
            } => format!("The GIF provider is busy. Try again in {seconds} seconds."),
            Self::RateLimited { .. } => {
                "The GIF provider is busy. Try again in a moment.".to_owned()
            }
            Self::Unavailable => "The GIF provider is unavailable right now.".to_owned(),
            Self::InvalidResponse => "The GIF provider returned an unexpected response.".to_owned(),
            Self::Network => "The GIF provider could not be reached.".to_owned(),
            Self::InvalidRequest(message) => message.to_string(),
        }
    }

    /// Whether retrying the same request may succeed.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::RateLimited { .. } | Self::Unavailable | Self::Network
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_messages_are_actionable_and_do_not_leak_values() {
        assert!(GifError::MissingKey.user_message().contains("[gif]"));
        assert!(GifError::Unauthorized.user_message().contains("api_key"));
        assert_eq!(
            GifError::RateLimited {
                retry_after_seconds: Some(12)
            }
            .user_message(),
            "The GIF provider is busy. Try again in 12 seconds."
        );
        assert!(GifError::Network.user_message().contains("reached"));
    }

    #[test]
    fn only_transient_errors_are_retryable() {
        assert!(GifError::Unavailable.is_retryable());
        assert!(GifError::Network.is_retryable());
        assert!(GifError::RateLimited {
            retry_after_seconds: None
        }
        .is_retryable());
        assert!(!GifError::MissingKey.is_retryable());
        assert!(!GifError::Unauthorized.is_retryable());
        assert!(!GifError::InvalidResponse.is_retryable());
    }
}
