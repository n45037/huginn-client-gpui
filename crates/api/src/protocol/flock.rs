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

//! Flock discovery, listing, and search wire types.

use serde::{Deserialize, Serialize};
use url::Url;

use super::{
    chat::PageInfo,
    common::Timestamp,
    well_known::{ApiInfo, Features, GatewayInfo, NestLimits, SoftwareInfo},
};
use crate::{
    error::ApiError,
    validation::{
        is_api_version, is_feature_name, is_nest_id, is_public_key, is_secure_or_loopback,
        is_spec_version, is_tag,
    },
};

/// The public flock discovery document at `/.well-known/huginn-flock.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlockWellKnown {
    /// Protocol spec version implemented by the flock.
    pub spec_version: String,
    /// Public flock metadata.
    pub flock: FlockSummary,
    /// REST API advertisement.
    pub api: ApiInfo,
    /// Open feature flags.
    #[serde(default)]
    pub features: Features,
    /// Optional informational limits.
    #[serde(default)]
    pub limits: Option<FlockLimits>,
}

impl FlockWellKnown {
    /// Whether a feature flag is explicitly true.
    pub fn feature(&self, name: &str) -> bool {
        self.features.get(name).copied().unwrap_or(false)
    }

    /// Rejects malformed required fields from an untrusted response.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_spec_version(&self.spec_version) {
            return Err(ApiError::Decode(
                "flock well-known spec_version is invalid".to_owned(),
            ));
        }
        self.flock.validate()?;
        validate_api_info(&self.api, &self.flock.public_url, "flock")?;
        if let Some(limits) = &self.limits {
            limits.validate()?;
        }
        Ok(())
    }
}

/// Public metadata for one flock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlockSummary {
    /// Display name.
    pub name: String,
    /// Short public description, or null.
    pub description: Option<String>,
    /// Canonical URL of the flock.
    pub public_url: String,
    /// Serving software, informational only.
    #[serde(default)]
    pub software: Option<SoftwareInfo>,
}

impl FlockSummary {
    fn validate(&self) -> Result<(), ApiError> {
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(ApiError::Decode("flock.name is invalid".to_owned()));
        }
        if self
            .description
            .as_ref()
            .is_some_and(|value| value.chars().count() > 2000)
        {
            return Err(ApiError::Decode("flock.description is too long".to_owned()));
        }
        let url = Url::parse(&self.public_url)
            .map_err(|_| ApiError::Decode("flock.public_url is not a URL".to_owned()))?;
        if !is_secure_or_loopback(&url) {
            return Err(ApiError::Decode("flock.public_url is not HTTPS".to_owned()));
        }
        if let Some(software) = &self.software {
            software.validate()?;
        }
        Ok(())
    }
}

/// Optional informational flock limits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlockLimits {
    /// Maximum listing tags.
    #[serde(default)]
    pub max_tags: Option<u32>,
    /// Advertised health-check interval in milliseconds.
    #[serde(default)]
    pub health_check_interval_ms: Option<u64>,
    /// Maximum report detail length.
    #[serde(default)]
    pub report_max_length: Option<u32>,
}

impl FlockLimits {
    fn validate(&self) -> Result<(), ApiError> {
        if self
            .max_tags
            .is_some_and(|value| !(1..=10).contains(&value))
        {
            return Err(ApiError::Decode(
                "flock.limits.max_tags is invalid".to_owned(),
            ));
        }
        if self
            .health_check_interval_ms
            .is_some_and(|value| !(1_000..=86_400_000).contains(&value))
        {
            return Err(ApiError::Decode(
                "flock.limits.health_check_interval_ms is invalid".to_owned(),
            ));
        }
        if self
            .report_max_length
            .is_some_and(|value| !(1..=2000).contains(&value))
        {
            return Err(ApiError::Decode(
                "flock.limits.report_max_length is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Public status of a listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlockListingStatus {
    /// Reachable and publicly listed.
    Listed,
    /// Listed but the last health check failed.
    Unreachable,
    /// Hidden from public endpoints; admin-only.
    Delisted,
}

impl FlockListingStatus {
    /// Whether public search may return this status.
    pub fn is_public(self) -> bool {
        matches!(self, Self::Listed | Self::Unreachable)
    }
}

/// One public directory listing. Metadata is a snapshot of the nest well-known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlockNest {
    /// Nest ID with the `nst_` prefix.
    pub nest_id: String,
    /// Canonical nest URL.
    pub url: String,
    /// Display name.
    pub name: String,
    /// Public description, or null.
    pub description: Option<String>,
    /// HTTPS icon URL, or null.
    pub icon_url: Option<String>,
    /// Search tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Protocol spec version advertised by the nest.
    pub spec_version: String,
    /// Raw nest Ed25519 public key as a discovery hint.
    pub public_key: String,
    /// REST API snapshot.
    pub api: ApiInfo,
    /// Gateway snapshot.
    pub gateway: GatewayInfo,
    /// Feature flags.
    #[serde(default)]
    pub features: Features,
    /// Optional public limits.
    #[serde(default)]
    pub limits: Option<NestLimits>,
    /// Serving software, informational only.
    #[serde(default)]
    pub software: Option<SoftwareInfo>,
    /// Directory status.
    pub status: FlockListingStatus,
    /// Last successful full verification.
    pub verified_at: Timestamp,
    /// Last successful well-known fetch.
    pub last_seen_at: Timestamp,
    /// Listing creation time.
    pub created_at: Timestamp,
    /// Last listing update.
    pub updated_at: Timestamp,
}

impl FlockNest {
    /// Whether a feature flag is explicitly true.
    pub fn feature(&self, name: &str) -> bool {
        self.features.get(name).copied().unwrap_or(false)
    }

    /// Rejects malformed listings before they reach the UI.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_nest_id(&self.nest_id) {
            return Err(ApiError::Decode(
                "flock listing nest_id is invalid".to_owned(),
            ));
        }
        let url = Url::parse(&self.url)
            .map_err(|_| ApiError::Decode("flock listing url is not a URL".to_owned()))?;
        if !is_secure_or_loopback(&url) {
            return Err(ApiError::Decode(
                "flock listing url is not HTTPS".to_owned(),
            ));
        }
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(ApiError::Decode("flock listing name is invalid".to_owned()));
        }
        if self
            .description
            .as_ref()
            .is_some_and(|value| value.chars().count() > 2000)
        {
            return Err(ApiError::Decode(
                "flock listing description is too long".to_owned(),
            ));
        }
        if let Some(icon) = &self.icon_url {
            let icon = Url::parse(icon)
                .map_err(|_| ApiError::Decode("flock listing icon is not a URL".to_owned()))?;
            if !is_secure_or_loopback(&icon) {
                return Err(ApiError::Decode(
                    "flock listing icon is not HTTPS".to_owned(),
                ));
            }
        }
        if self.tags.len() > 10 {
            return Err(ApiError::Decode(
                "flock listing has too many tags".to_owned(),
            ));
        }
        let mut seen = Vec::with_capacity(self.tags.len());
        for tag in &self.tags {
            if !is_tag(tag) {
                return Err(ApiError::Decode("flock listing tag is invalid".to_owned()));
            }
            if seen.contains(&tag) {
                return Err(ApiError::Decode(
                    "flock listing contains a duplicate tag".to_owned(),
                ));
            }
            seen.push(tag);
        }
        if !is_spec_version(&self.spec_version) {
            return Err(ApiError::Decode(
                "flock listing spec_version is invalid".to_owned(),
            ));
        }
        if !is_public_key(&self.public_key) {
            return Err(ApiError::Decode(
                "flock listing public_key is invalid".to_owned(),
            ));
        }
        validate_api_info(&self.api, &self.url, "listing")?;
        if self.gateway.versions.is_empty() {
            return Err(ApiError::Decode(
                "flock listing gateway.versions is empty".to_owned(),
            ));
        }
        if let Some(limits) = &self.limits {
            limits.validate()?;
        }
        if let Some(software) = &self.software {
            software.validate()?;
        }
        if !self.status.is_public() {
            return Err(ApiError::Decode(
                "public flock listing has a non-public status".to_owned(),
            ));
        }
        for timestamp in [
            &self.verified_at,
            &self.last_seen_at,
            &self.created_at,
            &self.updated_at,
        ] {
            timestamp
                .parse()
                .map_err(|_| ApiError::Decode("flock listing timestamp is invalid".to_owned()))?;
        }
        Ok(())
    }
}

/// `GET /api/v1/nests` response.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlockNestListResponse {
    /// Listings in the requested order.
    pub items: Vec<FlockNest>,
    /// Cursor metadata.
    pub page: PageInfo,
}

impl FlockNestListResponse {
    /// Validates every listing and the cursor envelope.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.page.validate()?;
        for listing in &self.items {
            listing.validate()?;
        }
        Ok(())
    }
}

/// Result ordering accepted by flock search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlockSort {
    /// Case-insensitive name ascending.
    #[default]
    Name,
    /// Newest last-seen first.
    LastSeen,
    /// Newest created first.
    Created,
}

impl FlockSort {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::LastSeen => "last_seen",
            Self::Created => "created",
        }
    }
}

/// One flock search request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockQuery {
    /// Case-insensitive text over name and description.
    pub text: Option<String>,
    /// Repeatable tags; every tag must match.
    pub tags: Vec<String>,
    /// Repeatable feature flags; every flag must be true.
    pub features: Vec<String>,
    /// Required REST API version such as `v1`.
    pub api_version: Option<String>,
    /// Result order.
    pub sort: FlockSort,
    /// Page size, 1-100.
    pub limit: u8,
    /// Opaque cursor from a previous page.
    pub cursor: Option<String>,
}

impl Default for FlockQuery {
    fn default() -> Self {
        Self {
            text: None,
            tags: Vec::new(),
            features: Vec::new(),
            api_version: None,
            sort: FlockSort::Name,
            limit: 50,
            cursor: None,
        }
    }
}

impl FlockQuery {
    /// Builds the default query.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the text query.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Adds a tag filter.
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// Adds a feature filter.
    pub fn with_feature(mut self, feature: impl Into<String>) -> Self {
        self.features.push(feature.into());
        self
    }

    /// Sets the required API version.
    pub fn with_api_version(mut self, version: impl Into<String>) -> Self {
        self.api_version = Some(version.into());
        self
    }

    /// Sets the sort order.
    pub fn with_sort(mut self, sort: FlockSort) -> Self {
        self.sort = sort;
        self
    }

    /// Sets the page size.
    pub fn with_limit(mut self, limit: u8) -> Self {
        self.limit = limit;
        self
    }

    /// Sets the cursor.
    pub fn with_cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }

    /// Rejects out-of-range or malformed filters before the request.
    pub fn validate(&self) -> Result<(), ApiError> {
        if let Some(text) = &self.text {
            let text = text.trim();
            if text.is_empty() || text.chars().count() > 200 {
                return Err(ApiError::InvalidRequest {
                    reason: "flock search text must be 1-200 characters".to_owned(),
                });
            }
        }
        if self.tags.len() > 10 {
            return Err(ApiError::InvalidRequest {
                reason: "flock search accepts at most 10 tags".to_owned(),
            });
        }
        let mut seen = Vec::with_capacity(self.tags.len());
        for tag in &self.tags {
            if !is_tag(tag) {
                return Err(ApiError::InvalidRequest {
                    reason: "flock search tag is invalid".to_owned(),
                });
            }
            if seen.contains(&tag) {
                return Err(ApiError::InvalidRequest {
                    reason: "flock search contains a duplicate tag".to_owned(),
                });
            }
            seen.push(tag);
        }
        if self.features.len() > 32 {
            return Err(ApiError::InvalidRequest {
                reason: "flock search accepts at most 32 features".to_owned(),
            });
        }
        let mut seen = Vec::with_capacity(self.features.len());
        for feature in &self.features {
            if !is_feature_name(feature) {
                return Err(ApiError::InvalidRequest {
                    reason: "flock search feature is invalid".to_owned(),
                });
            }
            if seen.contains(&feature) {
                return Err(ApiError::InvalidRequest {
                    reason: "flock search contains a duplicate feature".to_owned(),
                });
            }
            seen.push(feature);
        }
        if self
            .api_version
            .as_ref()
            .is_some_and(|version| !is_api_version(version))
        {
            return Err(ApiError::InvalidRequest {
                reason: "flock search api_version is invalid".to_owned(),
            });
        }
        if !(1..=100).contains(&self.limit) {
            return Err(ApiError::InvalidRequest {
                reason: "flock search limit must be 1-100".to_owned(),
            });
        }
        if self
            .cursor
            .as_ref()
            .is_some_and(|cursor| cursor.is_empty() || cursor.len() > 2048)
        {
            return Err(ApiError::InvalidRequest {
                reason: "flock search cursor is invalid".to_owned(),
            });
        }
        Ok(())
    }

    /// Query parameters in wire order.
    pub fn query_pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = Vec::new();
        if let Some(text) = &self.text {
            pairs.push(("q", text.trim().to_owned()));
        }
        for tag in &self.tags {
            pairs.push(("tag", tag.clone()));
        }
        for feature in &self.features {
            pairs.push(("feature", feature.clone()));
        }
        if let Some(version) = &self.api_version {
            pairs.push(("api_version", version.clone()));
        }
        pairs.push(("sort", self.sort.as_str().to_owned()));
        pairs.push(("limit", self.limit.to_string()));
        if let Some(cursor) = &self.cursor {
            pairs.push(("cursor", cursor.clone()));
        }
        pairs
    }
}

fn validate_api_info(api: &ApiInfo, origin: &str, label: &str) -> Result<(), ApiError> {
    if api.versions.is_empty() {
        return Err(ApiError::Decode(format!(
            "flock {label} api.versions is empty"
        )));
    }
    for version in &api.versions {
        if version.major().is_none() {
            return Err(ApiError::Decode(format!(
                "flock {label} api version is invalid"
            )));
        }
    }
    let base = Url::parse(&api.base_url)
        .map_err(|_| ApiError::Decode(format!("flock {label} api.base_url is not a URL")))?;
    if !is_secure_or_loopback(&base) {
        return Err(ApiError::Decode(format!(
            "flock {label} api.base_url is not HTTPS"
        )));
    }
    let origin = Url::parse(origin)
        .map_err(|_| ApiError::Decode(format!("flock {label} origin is not a URL")))?;
    if normalized_origin(&base) != normalized_origin(&origin) {
        return Err(ApiError::Decode(format!(
            "flock {label} api.base_url is not on the listing origin"
        )));
    }
    Ok(())
}

fn normalized_origin(url: &Url) -> (&str, Option<&str>, Option<u16>) {
    (url.scheme(), url.host_str(), url.port_or_known_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn well_known_json() -> Value {
        json!({
            "spec_version": "1.0.0-rc.1",
            "flock": {
                "name": "Example Flock",
                "description": "A test-only public directory.",
                "public_url": "https://flock.example.test",
                "software": {"name": "huginn-flock", "version": "0.1.0"}
            },
            "api": {
                "versions": ["v1"],
                "base_url": "https://flock.example.test/api/v1"
            },
            "features": {"reports": true, "federation": false},
            "limits": {
                "max_tags": 10,
                "health_check_interval_ms": 300000,
                "report_max_length": 2000
            }
        })
    }

    fn listing_json() -> Value {
        json!({
            "nest_id": "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "url": "https://nest.example.test",
            "name": "Example Nest",
            "description": "A test-only nest used in fixtures.",
            "icon_url": "https://nest.example.test/icon.png",
            "tags": ["gaming", "community"],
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
            "features": {"media": true, "voice": true},
            "limits": {"message_length": 4000, "attachment_mb": 25},
            "software": {"name": "huginn-nest", "version": "0.1.0"},
            "status": "listed",
            "verified_at": "2026-12-08T12:00:00.000Z",
            "last_seen_at": "2026-12-08T12:15:00.000Z",
            "created_at": "2026-12-08T12:00:00.000Z",
            "updated_at": "2026-12-08T12:15:00.000Z"
        })
    }

    #[test]
    fn well_known_parses_and_validates() {
        let document: FlockWellKnown =
            serde_json::from_value(well_known_json()).expect("well-known");
        document.validate().expect("valid");
        assert!(document.feature("reports"));
        assert!(!document.feature("federation"));
        assert_eq!(document.limits.expect("limits").max_tags, Some(10));
    }

    #[test]
    fn well_known_rejects_insecure_or_cross_origin_api() {
        let mut value = well_known_json();
        value["api"]["base_url"] = json!("http://flock.example.test/api/v1");
        let document: FlockWellKnown = serde_json::from_value(value).expect("well-known");
        assert!(document.validate().is_err());

        let mut value = well_known_json();
        value["api"]["base_url"] = json!("https://other.example.test/api/v1");
        let document: FlockWellKnown = serde_json::from_value(value).expect("well-known");
        assert!(document.validate().is_err());

        let mut value = well_known_json();
        value["api"]["versions"] = json!([]);
        let document: FlockWellKnown = serde_json::from_value(value).expect("well-known");
        assert!(document.validate().is_err());
    }

    #[test]
    fn listing_parses_and_validates() {
        let listing: FlockNest = serde_json::from_value(listing_json()).expect("listing");
        listing.validate().expect("valid");
        assert!(listing.feature("voice"));
        assert_eq!(listing.status, FlockListingStatus::Listed);
    }

    #[test]
    fn listing_rejects_bad_tags_keys_and_statuses() {
        for (field, bad) in [
            ("tags", json!(["Gaming"])),
            ("tags", json!(["gaming", "gaming"])),
            ("public_key", json!("short")),
            ("status", json!("delisted")),
            ("url", json!("http://nest.example.test")),
            ("verified_at", json!("tomorrow")),
        ] {
            let mut value = listing_json();
            value[field] = bad;
            let listing: FlockNest = serde_json::from_value(value).expect("listing");
            assert!(listing.validate().is_err(), "{field} should be rejected");
        }
    }

    #[test]
    fn list_response_validates_every_item() {
        let response: FlockNestListResponse = serde_json::from_value(json!({
            "items": [listing_json()],
            "page": {"next": null, "prev": null, "has_more": false}
        }))
        .expect("response");
        response.validate().expect("valid");
    }

    #[test]
    fn query_validates_and_builds_wire_pairs() {
        let query = FlockQuery::new()
            .with_text("  space  ")
            .with_tag("gaming")
            .with_feature("voice")
            .with_api_version("v1")
            .with_sort(FlockSort::LastSeen)
            .with_limit(25)
            .with_cursor("cursor");
        query.validate().expect("valid");
        let pairs = query.query_pairs();
        assert!(pairs.contains(&("q", "space".to_owned())));
        assert!(pairs.contains(&("tag", "gaming".to_owned())));
        assert!(pairs.contains(&("feature", "voice".to_owned())));
        assert!(pairs.contains(&("api_version", "v1".to_owned())));
        assert!(pairs.contains(&("sort", "last_seen".to_owned())));
        assert!(pairs.contains(&("limit", "25".to_owned())));
        assert!(pairs.contains(&("cursor", "cursor".to_owned())));
    }

    #[test]
    fn query_rejects_bad_values() {
        for query in [
            FlockQuery::new().with_text("   "),
            FlockQuery::new().with_tag("Bad"),
            FlockQuery::new().with_limit(0),
            FlockQuery::new().with_limit(101),
            FlockQuery::new().with_feature("Voice"),
            FlockQuery::new().with_api_version("1"),
        ] {
            assert!(query.validate().is_err());
        }
    }
}
