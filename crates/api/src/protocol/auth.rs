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

//! Authentication wire types and the registration profile.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use zeroize::Zeroize;

use super::{common::Timestamp, user::UserSummary};
use crate::{
    error::ApiError,
    validation::{
        is_challenge, is_display_name, is_invite_code, is_nest_id, is_username, normalize_username,
    },
};

/// Request body for `POST /api/v1/auth/challenge`.
#[derive(Serialize)]
pub(crate) struct ChallengeRequest<'a> {
    pub public_key: &'a str,
}

/// Response body for `POST /api/v1/auth/challenge`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ChallengeResponse {
    /// Nest ID bound into the canonical signing bytes.
    pub nest_id: String,
    /// Single-use 32-byte challenge, base64url.
    pub challenge: String,
    /// Challenge expiry.
    pub expires_at: Timestamp,
}

impl ChallengeResponse {
    /// Rejects malformed values before they are signed.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_nest_id(&self.nest_id) {
            return Err(ApiError::Decode("challenge.nest_id is invalid".to_owned()));
        }
        if !is_challenge(&self.challenge) {
            return Err(ApiError::Decode(
                "challenge.challenge is not 32 base64url bytes".to_owned(),
            ));
        }
        self.expires_at
            .parse()
            .map_err(|_| ApiError::Decode("challenge.expires_at is invalid".to_owned()))?;
        Ok(())
    }
}

/// Request body for `POST /api/v1/auth/verify`.
#[derive(Serialize)]
pub(crate) struct VerifyRequest<'a> {
    pub public_key: &'a str,
    pub challenge: &'a str,
    pub signature: &'a str,
}

/// Request body for `POST /api/v1/auth/register`.
#[derive(Serialize)]
pub(crate) struct RegisterRequest<'a> {
    pub public_key: &'a str,
    pub challenge: &'a str,
    pub signature: &'a str,
    pub username: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invite_code: Option<&'a str>,
}

/// Request body for `POST /api/v1/auth/refresh`.
#[derive(Serialize)]
pub(crate) struct RefreshRequest<'a> {
    pub refresh_token: &'a str,
}

/// Request body for `POST /api/v1/auth/logout`.
#[derive(Serialize)]
pub(crate) struct LogoutRequest<'a> {
    pub refresh_token: &'a str,
}

/// A rotating access/refresh token pair.
///
/// Tokens are opaque secrets. The type has a redacted [`fmt::Debug`] output and
/// zeroizes both values on drop.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct TokenPair {
    /// Always `Bearer`.
    pub token_type: String,
    /// Short-lived bearer token. Never log or display.
    pub access_token: String,
    /// Access-token expiry.
    pub access_expires_at: Timestamp,
    /// Rotating refresh token. Never log or display.
    pub refresh_token: String,
    /// Refresh-token expiry.
    pub refresh_expires_at: Timestamp,
    /// The authenticated user summary.
    pub user: UserSummary,
}

impl TokenPair {
    /// Rejects malformed or non-bearer token responses.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.token_type != "Bearer" {
            return Err(ApiError::Decode(
                "token response is not a Bearer pair".to_owned(),
            ));
        }
        if !(16..=4096).contains(&self.access_token.len())
            || !(16..=4096).contains(&self.refresh_token.len())
        {
            return Err(ApiError::Decode(
                "token response has invalid lengths".to_owned(),
            ));
        }
        self.access_expires_at
            .parse()
            .map_err(|_| ApiError::Decode("access_expires_at is invalid".to_owned()))?;
        self.refresh_expires_at
            .parse()
            .map_err(|_| ApiError::Decode("refresh_expires_at is invalid".to_owned()))?;
        self.user.validate()?;
        Ok(())
    }

    /// Parsed access-token expiry.
    pub fn access_expiry(&self) -> Result<OffsetDateTime, time::error::Parse> {
        self.access_expires_at.parse()
    }

    /// Parsed refresh-token expiry.
    pub fn refresh_expiry(&self) -> Result<OffsetDateTime, time::error::Parse> {
        self.refresh_expires_at.parse()
    }

    /// Whether the access token is expired at `now`.
    pub fn is_access_expired(&self, now: OffsetDateTime) -> bool {
        self.access_expiry().is_ok_and(|expiry| expiry <= now)
    }
}

impl fmt::Debug for TokenPair {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TokenPair")
            .field("token_type", &self.token_type)
            .field("access_token", &"[REDACTED]")
            .field("access_expires_at", &self.access_expires_at)
            .field("refresh_token", &"[REDACTED]")
            .field("refresh_expires_at", &self.refresh_expires_at)
            .field("user", &self.user)
            .finish()
    }
}

impl Drop for TokenPair {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}

/// The initial profile supplied when a public key registers on a nest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistrationProfile {
    /// Unique, case-insensitive handle. Normalized to lowercase.
    pub username: String,
    /// Display name, defaults to the username when absent.
    pub display_name: Option<String>,
    /// Invite code required by closed nests.
    pub invite_code: Option<String>,
}

impl RegistrationProfile {
    /// Creates a profile with a username.
    pub fn new(username: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            display_name: None,
            invite_code: None,
        }
    }

    /// Sets a display name.
    pub fn with_display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = Some(display_name.into());
        self
    }

    /// Sets an invite code.
    pub fn with_invite_code(mut self, invite_code: impl Into<String>) -> Self {
        self.invite_code = Some(invite_code.into());
        self
    }

    /// Trims and lowercases the username and drops empty optional fields.
    pub fn normalized(mut self) -> Self {
        self.username = normalize_username(&self.username);
        self.display_name = self
            .display_name
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        self.invite_code = self
            .invite_code
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        self
    }

    /// Validates the normalized form against the registration schema.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_username(&self.username) {
            return Err(ApiError::InvalidRequest {
                reason: "username does not match the registration pattern".to_owned(),
            });
        }
        if let Some(display_name) = &self.display_name {
            if !is_display_name(display_name) {
                return Err(ApiError::InvalidRequest {
                    reason: "display name must be 1 to 64 characters".to_owned(),
                });
            }
        }
        if let Some(invite_code) = &self.invite_code {
            if !is_invite_code(invite_code) {
                return Err(ApiError::InvalidRequest {
                    reason: "invite code is not valid".to_owned(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_pair() -> TokenPair {
        TokenPair {
            token_type: "Bearer".to_owned(),
            access_token: "a".repeat(32),
            access_expires_at: Timestamp::new("2026-12-08T12:15:00.000Z"),
            refresh_token: "r".repeat(32),
            refresh_expires_at: Timestamp::new("2027-01-07T12:00:00.000Z"),
            user: UserSummary {
                id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
                display_name: "Ada".to_owned(),
                avatar_url: None,
                created_at: Timestamp::new("2026-12-08T12:00:00.000Z"),
            },
        }
    }

    #[test]
    fn valid_token_pair_passes_and_parses_expiry() {
        let tokens = token_pair();
        assert!(tokens.validate().is_ok());
        assert!(tokens.access_expiry().is_ok());
        assert!(tokens.refresh_expiry().is_ok());
        let before = OffsetDateTime::parse(
            "2026-12-08T12:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .expect("instant");
        let after = OffsetDateTime::parse(
            "2026-12-08T12:30:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .expect("instant");
        assert!(!tokens.is_access_expired(before));
        assert!(tokens.is_access_expired(after));
    }

    #[test]
    fn debug_output_redacts_tokens() {
        let tokens = token_pair();
        let debug = format!("{tokens:?}");
        assert!(debug.contains("REDACTED"));
        assert!(!debug.contains(tokens.access_token.as_str()));
        assert!(!debug.contains(tokens.refresh_token.as_str()));
    }

    #[test]
    fn non_bearer_and_short_tokens_are_rejected() {
        let mut tokens = token_pair();
        tokens.token_type = "Basic".to_owned();
        assert!(tokens.validate().is_err());

        let mut tokens = token_pair();
        tokens.access_token = "short".to_owned();
        assert!(tokens.validate().is_err());
    }

    #[test]
    fn normalized_profiles_follow_the_schema() {
        let profile = RegistrationProfile::new("  Ada.Lovelace  ")
            .with_display_name("  Ada  ")
            .with_invite_code("  invite-1  ")
            .normalized();
        assert_eq!(profile.username, "ada.lovelace");
        assert_eq!(profile.display_name.as_deref(), Some("Ada"));
        assert_eq!(profile.invite_code.as_deref(), Some("invite-1"));
        assert!(profile.validate().is_ok());
    }

    #[test]
    fn invalid_profiles_are_rejected_without_echoing_values() {
        let profile = RegistrationProfile::new("Ada");
        let error = profile
            .validate()
            .expect_err("uppercase must be normalized first");
        assert!(error.user_message().contains("Check the values"));

        let profile = RegistrationProfile::new("a");
        assert!(profile.validate().is_err());

        let profile = RegistrationProfile::new("ada").with_invite_code("bad invite");
        assert!(profile.validate().is_err());
    }

    #[test]
    fn challenge_values_are_validated() {
        let challenge = ChallengeResponse {
            nest_id: "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            challenge: "A".repeat(43),
            expires_at: Timestamp::new("2026-12-08T12:01:00.000Z"),
        };
        assert!(challenge.validate().is_ok());

        let mut bad = challenge;
        bad.challenge = "short".to_owned();
        assert!(bad.validate().is_err());
    }
}
