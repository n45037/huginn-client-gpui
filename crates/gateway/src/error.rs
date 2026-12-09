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

//! Typed gateway errors.
//!
//! Errors never include access tokens, resume tokens, event payloads, or
//! message contents. Server close reasons are diagnostic only and are not shown
//! verbatim to users.

use thiserror::Error;

/// Errors produced while connecting to or maintaining the gateway.
#[derive(Debug, Error)]
pub enum GatewayError {
    /// The connection configuration was invalid.
    #[error("invalid gateway configuration: {reason}")]
    InvalidConfig {
        /// Why the configuration was rejected.
        reason: String,
    },

    /// The transport could not connect or read/write a frame.
    #[error("gateway transport failed: {0}")]
    Transport(String),

    /// A frame violated the v1 lifecycle or message order.
    #[error("gateway protocol error: {0}")]
    Protocol(String),

    /// A frame could not be decoded into its expected shape.
    #[error("gateway frame could not be decoded: {0}")]
    Decode(String),

    /// A handshake or heartbeat stage timed out.
    #[error("gateway {stage} timed out")]
    Timeout {
        /// The stage that timed out, such as `hello` or `ready`.
        stage: &'static str,
    },

    /// The gateway advertised a version this client does not support.
    #[error("gateway version {advertised} is not supported")]
    UnsupportedVersion {
        /// Version advertised by the gateway.
        advertised: String,
    },

    /// The gateway closed the connection.
    #[error("gateway closed the connection")]
    Closed {
        /// WebSocket close code, when the peer supplied one.
        code: Option<u16>,
        /// Diagnostic close reason. Never shown verbatim to users.
        reason: String,
    },

    /// An internal lock or invariant failed.
    #[error("gateway client internal error: {0}")]
    Internal(String),
}

impl GatewayError {
    /// The close code, when the error came from a close frame.
    pub fn close_code(&self) -> Option<u16> {
        match self {
            Self::Closed { code, .. } => *code,
            _ => None,
        }
    }

    /// A stable, user-facing sentence with no untrusted text.
    pub fn user_message(&self) -> &'static str {
        match self {
            Self::InvalidConfig { .. } => "The gateway connection is misconfigured.",
            Self::Transport(_) => "Could not reach the nest gateway.",
            Self::Protocol(_) | Self::Decode(_) => "The nest gateway sent an unexpected message.",
            Self::Timeout { .. } => "The nest gateway did not respond in time.",
            Self::UnsupportedVersion { .. } => {
                "This nest gateway does not support this client version."
            }
            Self::Closed { .. } => "The nest gateway closed the connection.",
            Self::Internal(_) => "The client could not maintain the gateway session.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_messages_do_not_echo_server_text() {
        let error = GatewayError::Closed {
            code: Some(4002),
            reason: "token=secret".to_owned(),
        };
        assert_eq!(error.close_code(), Some(4002));
        assert!(!error.user_message().contains("secret"));
        assert_eq!(
            GatewayError::UnsupportedVersion {
                advertised: "9".to_owned()
            }
            .user_message(),
            "This nest gateway does not support this client version."
        );
    }
}
