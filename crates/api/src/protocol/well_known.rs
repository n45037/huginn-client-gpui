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

//! The public nest discovery document at `/.well-known/huginn`.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    error::ApiError,
    validation::{
        is_api_version, is_gateway_version, is_nest_id, is_public_key, is_secure_or_loopback,
        is_secure_websocket_or_loopback, is_spec_version,
    },
};

/// Feature flags advertised by a nest.
///
/// The map is open: unknown flags are preserved and ignored by older clients.
/// An absent flag and an explicit false both mean unavailable.
pub type Features = BTreeMap<String, bool>;

/// The public discovery document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WellKnown {
    /// Protocol spec version implemented by the nest.
    pub spec_version: String,
    /// Public nest metadata.
    pub nest: NestSummary,
    /// Nest Ed25519 identity key, required for flock registration.
    #[serde(default)]
    pub public_key: Option<String>,
    /// Optional search tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Serving software, informational only.
    #[serde(default)]
    pub software: Option<SoftwareInfo>,
    /// REST API advertisement.
    pub api: ApiInfo,
    /// Gateway advertisement.
    pub gateway: GatewayInfo,
    /// Feature flags.
    pub features: Features,
    /// Optional public limits.
    #[serde(default)]
    pub limits: Option<NestLimits>,
}

impl WellKnown {
    /// Whether a feature flag is explicitly true.
    pub fn feature(&self, name: &str) -> bool {
        self.features.get(name).copied().unwrap_or(false)
    }

    /// Whether voice is available: explicit `voice`, otherwise `media`.
    pub fn voice_enabled(&self) -> bool {
        self.features
            .get("voice")
            .copied()
            .unwrap_or_else(|| self.feature("media"))
    }

    /// Whether video is available: explicit `video`, otherwise `media`.
    pub fn video_enabled(&self) -> bool {
        self.features
            .get("video")
            .copied()
            .unwrap_or_else(|| self.feature("media"))
    }

    /// Rejects malformed required fields from an untrusted response.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_spec_version(&self.spec_version) {
            return Err(ApiError::Decode(
                "well-known spec_version is invalid".to_owned(),
            ));
        }
        self.nest.validate()?;

        if let Some(public_key) = &self.public_key {
            if !is_public_key(public_key) {
                return Err(ApiError::Decode(
                    "well-known public_key is not a 32-byte base64url key".to_owned(),
                ));
            }
        }
        if self.feature("flock_registration") && self.public_key.is_none() {
            return Err(ApiError::Decode(
                "well-known requires public_key for flock registration".to_owned(),
            ));
        }
        if self.api.versions.is_empty() {
            return Err(ApiError::Decode(
                "well-known api.versions is empty".to_owned(),
            ));
        }
        if self.gateway.versions.is_empty() {
            return Err(ApiError::Decode(
                "well-known gateway.versions is empty".to_owned(),
            ));
        }

        let api_base = Url::parse(&self.api.base_url)
            .map_err(|_| ApiError::Decode("well-known api.base_url is not a URL".to_owned()))?;
        if !is_secure_or_loopback(&api_base) {
            return Err(ApiError::Decode(
                "well-known api.base_url is not HTTPS".to_owned(),
            ));
        }

        let gateway = Url::parse(&self.gateway.url)
            .map_err(|_| ApiError::Decode("well-known gateway.url is not a URL".to_owned()))?;
        if !is_secure_websocket_or_loopback(&gateway) {
            return Err(ApiError::Decode(
                "well-known gateway.url is not WSS".to_owned(),
            ));
        }

        if let Some(limits) = &self.limits {
            limits.validate()?;
        }
        if let Some(software) = &self.software {
            software.validate()?;
        }
        Ok(())
    }
}

/// Public metadata for one nest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NestSummary {
    /// Nest ID with the `nst_` prefix.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Short public description, or null.
    pub description: Option<String>,
    /// HTTPS icon URL, or null.
    pub icon_url: Option<String>,
    /// Canonical URL of the nest.
    pub public_url: String,
}

impl NestSummary {
    fn validate(&self) -> Result<(), ApiError> {
        if !is_nest_id(&self.id) {
            return Err(ApiError::Decode("well-known nest.id is invalid".to_owned()));
        }
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(ApiError::Decode(
                "well-known nest.name is invalid".to_owned(),
            ));
        }
        let public_url = Url::parse(&self.public_url)
            .map_err(|_| ApiError::Decode("well-known nest.public_url is not a URL".to_owned()))?;
        if !is_secure_or_loopback(&public_url) {
            return Err(ApiError::Decode(
                "well-known nest.public_url is not HTTPS".to_owned(),
            ));
        }
        if let Some(icon) = &self.icon_url {
            let icon = Url::parse(icon).map_err(|_| {
                ApiError::Decode("well-known nest.icon_url is not a URL".to_owned())
            })?;
            if !is_secure_or_loopback(&icon) {
                return Err(ApiError::Decode(
                    "well-known nest.icon_url is not HTTPS".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// REST API advertisement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiInfo {
    /// Supported REST path versions, highest first per the schema.
    pub versions: Vec<ApiVersion>,
    /// Base URL for REST calls.
    pub base_url: String,
}

/// A REST path version such as `v1`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ApiVersion(String);

impl ApiVersion {
    /// Wraps a wire value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The wire string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The numeric major version when the value is well formed.
    pub fn major(&self) -> Option<u32> {
        if !is_api_version(&self.0) {
            return None;
        }
        self.0[1..].parse().ok()
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Gateway advertisement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GatewayInfo {
    /// Supported gateway versions, highest first per the schema.
    pub versions: Vec<GatewayVersion>,
    /// WebSocket URL.
    pub url: String,
}

/// A gateway version such as `1`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GatewayVersion(String);

impl GatewayVersion {
    /// Wraps a wire value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The wire string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The numeric version when the value is well formed.
    pub fn major(&self) -> Option<u32> {
        if !is_gateway_version(&self.0) {
            return None;
        }
        self.0.parse().ok()
    }
}

impl fmt::Display for GatewayVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Serving software name and version. Informational only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoftwareInfo {
    /// Software identifier.
    pub name: String,
    /// Software version.
    pub version: String,
}

impl SoftwareInfo {
    pub(crate) fn validate(&self) -> Result<(), ApiError> {
        if self.name.is_empty() || self.name.chars().count() > 64 {
            return Err(ApiError::Decode(
                "well-known software.name is invalid".to_owned(),
            ));
        }
        if self.version.is_empty() || self.version.chars().count() > 64 {
            return Err(ApiError::Decode(
                "well-known software.version is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Public limits advertised by a nest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NestLimits {
    /// Maximum message length in Unicode code points.
    pub message_length: u32,
    /// Maximum upload size in mebibytes.
    pub attachment_mb: u32,
}

impl NestLimits {
    pub(crate) fn validate(&self) -> Result<(), ApiError> {
        if !(1..=100_000).contains(&self.message_length)
            || !(1..=1024).contains(&self.attachment_mb)
        {
            return Err(ApiError::Decode("well-known limits are invalid".to_owned()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> WellKnown {
        WellKnown {
            spec_version: "1.0.0-rc.1".to_owned(),
            nest: NestSummary {
                id: "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
                name: "Test Nest".to_owned(),
                description: None,
                icon_url: None,
                public_url: "https://nest.example.test".to_owned(),
            },
            public_key: None,
            tags: vec!["test".to_owned()],
            software: Some(SoftwareInfo {
                name: "huginn-nest".to_owned(),
                version: "0.1.0".to_owned(),
            }),
            api: ApiInfo {
                versions: vec![ApiVersion::new("v1")],
                base_url: "https://nest.example.test".to_owned(),
            },
            gateway: GatewayInfo {
                versions: vec![GatewayVersion::new("1")],
                url: "wss://nest.example.test/gateway".to_owned(),
            },
            features: Features::from([("text".to_owned(), true)]),
            limits: Some(NestLimits {
                message_length: 4000,
                attachment_mb: 25,
            }),
        }
    }

    #[test]
    fn valid_document_passes() {
        assert!(document().validate().is_ok());
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let json = serde_json::json!({
            "spec_version": "1.0.0-rc.1",
            "nest": {
                "id": "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "name": "Test Nest",
                "description": null,
                "icon_url": null,
                "public_url": "https://nest.example.test",
                "future_field": true
            },
            "api": {
                "versions": ["v1"],
                "base_url": "https://nest.example.test",
                "future_field": "ignored"
            },
            "gateway": {
                "versions": ["1"],
                "url": "wss://nest.example.test/gateway"
            },
            "features": { "text": true, "future": false },
            "future_top_level": { "nested": [1, 2, 3] }
        });
        let parsed: WellKnown = serde_json::from_value(json).expect("parse document");
        assert_eq!(parsed.nest.name, "Test Nest");
        assert!(parsed.feature("text"));
        assert!(!parsed.feature("future"));
        assert!(parsed.validate().is_ok());
    }

    #[test]
    fn flock_registration_requires_a_public_key() {
        let mut document = document();
        document
            .features
            .insert("flock_registration".to_owned(), true);
        assert!(document.validate().is_err());
        document.public_key = Some("A".repeat(43));
        assert!(document.validate().is_ok());
    }

    #[test]
    fn insecure_api_and_gateway_urls_are_rejected() {
        let mut document = document();
        document.api.base_url = "http://nest.example.test".to_owned();
        assert!(document.validate().is_err());

        let mut document = self::document();
        document.gateway.url = "ws://nest.example.test/gateway".to_owned();
        assert!(document.validate().is_err());
    }

    #[test]
    fn versions_expose_numeric_majors() {
        assert_eq!(ApiVersion::new("v1").major(), Some(1));
        assert_eq!(ApiVersion::new("v2").major(), Some(2));
        assert_eq!(ApiVersion::new("1").major(), None);
        assert_eq!(GatewayVersion::new("1").major(), Some(1));
        assert_eq!(GatewayVersion::new("v1").major(), None);
    }

    #[test]
    fn voice_and_video_inherit_the_media_flag() {
        let mut document = document();
        document.features.clear();
        document.features.insert("media".to_owned(), true);
        assert!(document.voice_enabled());
        assert!(document.video_enabled());

        document.features.insert("voice".to_owned(), false);
        assert!(!document.voice_enabled());
        assert!(document.video_enabled());

        document.features.insert("video".to_owned(), false);
        assert!(!document.video_enabled());

        document.features.clear();
        assert!(!document.voice_enabled());
        assert!(!document.video_enabled());
    }
}
