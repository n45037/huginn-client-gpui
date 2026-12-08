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

//! High-level login-or-register flow.

use time::OffsetDateTime;

use crate::{
    client::{DiscoveredNest, NestClient},
    error::ApiError,
    protocol::auth::{RegistrationProfile, TokenPair},
};
use huginn_identity::Identity;

/// A discovered nest plus a live token pair.
#[derive(Debug)]
pub struct AuthSession {
    /// Discovery metadata and negotiated versions.
    pub discovery: DiscoveredNest,
    /// Current rotating token pair.
    pub tokens: TokenPair,
}

impl AuthSession {
    /// Authenticates an existing account, or registers a new one when a
    /// profile is supplied.
    ///
    /// The flow always starts with verify. A `404 not_registered` response
    /// means the key is new on this nest; with a profile, the client requests a
    /// fresh challenge and calls register. A `409 already_registered` race
    /// falls back to verify once more. Expired challenges are retried once.
    pub async fn authenticate(
        client: &NestClient,
        identity: &Identity,
        profile: Option<&RegistrationProfile>,
    ) -> Result<Self, ApiError> {
        let discovery = client.discover().await?;
        let profile = profile
            .cloned()
            .map(|profile| {
                let profile = profile.normalized();
                profile.validate().map(|()| profile)
            })
            .transpose()?;
        let public_key = identity.public_key();

        for attempt in 0..2 {
            let challenge = client.request_challenge(&public_key).await?;
            if challenge.nest_id != discovery.well_known.nest.id {
                return Err(ApiError::Decode(
                    "challenge nest ID does not match discovery".to_owned(),
                ));
            }
            if challenge.expires_at.is_past(OffsetDateTime::now_utc()) {
                if attempt == 0 {
                    continue;
                }
                return Err(ApiError::InvalidRequest {
                    reason: "the nest issued an already-expired challenge".to_owned(),
                });
            }

            let signature = identity.sign_auth_challenge(&challenge.nest_id, &challenge.challenge);
            match client.verify(&public_key, &challenge, &signature).await {
                Ok(tokens) => {
                    return Ok(Self { discovery, tokens });
                }
                Err(error) if error.is_challenge_expired() && attempt == 0 => continue,
                Err(error) if error.is_not_registered() => {
                    let Some(profile) = profile.as_ref() else {
                        return Err(ApiError::RegistrationRequired {
                            nest_id: challenge.nest_id.clone(),
                        });
                    };
                    return Self::register(client, identity, profile, discovery).await;
                }
                Err(error) => return Err(error),
            }
        }

        Err(ApiError::InvalidRequest {
            reason: "the nest kept rejecting fresh challenges".to_owned(),
        })
    }

    async fn register(
        client: &NestClient,
        identity: &Identity,
        profile: &RegistrationProfile,
        discovery: DiscoveredNest,
    ) -> Result<Self, ApiError> {
        let public_key = identity.public_key();
        let challenge = client.request_challenge(&public_key).await?;
        if challenge.nest_id != discovery.well_known.nest.id {
            return Err(ApiError::Decode(
                "challenge nest ID does not match discovery".to_owned(),
            ));
        }
        let signature = identity.sign_auth_challenge(&challenge.nest_id, &challenge.challenge);
        match client
            .register(&public_key, &challenge, &signature, profile)
            .await
        {
            Ok(tokens) => Ok(Self { discovery, tokens }),
            Err(error) if error.is_already_registered() => {
                let challenge = client.request_challenge(&public_key).await?;
                if challenge.nest_id != discovery.well_known.nest.id {
                    return Err(ApiError::Decode(
                        "challenge nest ID does not match discovery".to_owned(),
                    ));
                }
                let signature =
                    identity.sign_auth_challenge(&challenge.nest_id, &challenge.challenge);
                let tokens = client.verify(&public_key, &challenge, &signature).await?;
                Ok(Self { discovery, tokens })
            }
            Err(error) => Err(error),
        }
    }

    /// Rotates the refresh token and replaces the in-memory pair.
    pub async fn refresh(&mut self, client: &NestClient) -> Result<(), ApiError> {
        let tokens = client.refresh(&self.tokens.refresh_token).await?;
        self.tokens = tokens;
        Ok(())
    }

    /// Revokes the refresh token on the nest. The caller must clear local
    /// tokens even when this returns an error.
    pub async fn logout(&self, client: &NestClient) -> Result<(), ApiError> {
        client.logout(&self.tokens.refresh_token).await
    }
}
