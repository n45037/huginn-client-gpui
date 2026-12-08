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

//! User wire types.

use serde::{Deserialize, Serialize};
use url::Url;

use super::common::Timestamp;
use crate::{
    error::ApiError,
    validation::{is_display_name, is_secure_or_loopback, is_user_id},
};

/// Public summary of a user, as returned by authentication endpoints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSummary {
    /// Opaque per-nest user ID with the `usr_` prefix.
    pub id: String,
    /// Display name shown in the UI.
    pub display_name: String,
    /// HTTPS avatar URL, or null when unset.
    pub avatar_url: Option<String>,
    /// Account creation timestamp.
    pub created_at: Timestamp,
}

impl UserSummary {
    /// Rejects malformed identity fields from an untrusted response.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_user_id(&self.id) {
            return Err(ApiError::Decode("user.id is not a usr_ ULID".to_owned()));
        }
        if !is_display_name(&self.display_name) {
            return Err(ApiError::Decode("user.display_name is invalid".to_owned()));
        }
        if let Some(avatar) = &self.avatar_url {
            let url = Url::parse(avatar)
                .map_err(|_| ApiError::Decode("user.avatar_url is not a URL".to_owned()))?;
            if !is_secure_or_loopback(&url) {
                return Err(ApiError::Decode("user.avatar_url is not HTTPS".to_owned()));
            }
        }
        self.created_at
            .parse()
            .map_err(|_| ApiError::Decode("user.created_at is not RFC 3339".to_owned()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> UserSummary {
        UserSummary {
            id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            display_name: "Ada".to_owned(),
            avatar_url: None,
            created_at: Timestamp::new("2026-12-08T12:00:00.000Z"),
        }
    }

    #[test]
    fn valid_user_summary_passes() {
        assert!(user().validate().is_ok());
    }

    #[test]
    fn malformed_ids_and_urls_are_rejected() {
        let mut malformed = user();
        malformed.id = "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned();
        assert!(malformed.validate().is_err());

        let mut avatar = user();
        avatar.avatar_url = Some("http://nest.example.test/avatar.png".to_owned());
        assert!(avatar.validate().is_err());
    }
}
