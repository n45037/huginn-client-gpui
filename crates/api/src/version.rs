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

//! Highest-common-version negotiation against nest discovery metadata.

use crate::{error::ApiError, protocol::well_known::WellKnown};

/// REST path versions understood by this client, highest first.
pub const SUPPORTED_API_VERSIONS: &[u32] = &[1];

/// Gateway versions understood by this client, highest first.
pub const SUPPORTED_GATEWAY_VERSIONS: &[u32] = &[1];

/// The versions selected for one nest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NegotiatedVersions {
    /// Selected REST major version.
    pub api: u32,
    /// Selected gateway major version.
    pub gateway: u32,
}

/// Selects the highest REST and gateway versions shared with the nest.
///
/// Both families must have a match. There is no partial connection when only
/// one side is compatible.
pub fn negotiate(well_known: &WellKnown) -> Result<NegotiatedVersions, ApiError> {
    let api = well_known
        .api
        .versions
        .iter()
        .filter_map(|version| version.major())
        .filter(|version| SUPPORTED_API_VERSIONS.contains(version))
        .max();

    let gateway = well_known
        .gateway
        .versions
        .iter()
        .filter_map(|version| version.major())
        .filter(|version| SUPPORTED_GATEWAY_VERSIONS.contains(version))
        .max();

    match (api, gateway) {
        (Some(api), Some(gateway)) => Ok(NegotiatedVersions { api, gateway }),
        _ => Err(ApiError::Incompatible {
            nest_api: well_known
                .api
                .versions
                .iter()
                .map(|version| version.as_str().to_owned())
                .collect(),
            nest_gateway: well_known
                .gateway
                .versions
                .iter()
                .map(|version| version.as_str().to_owned())
                .collect(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::well_known::{
        ApiInfo, ApiVersion, Features, GatewayInfo, GatewayVersion, NestSummary,
    };

    fn document(api: &[&str], gateway: &[&str]) -> WellKnown {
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
            tags: Vec::new(),
            software: None,
            api: ApiInfo {
                versions: api.iter().map(|value| ApiVersion::new(*value)).collect(),
                base_url: "https://nest.example.test".to_owned(),
            },
            gateway: GatewayInfo {
                versions: gateway
                    .iter()
                    .map(|value| GatewayVersion::new(*value))
                    .collect(),
                url: "wss://nest.example.test/gateway".to_owned(),
            },
            features: Features::new(),
            limits: None,
        }
    }

    #[test]
    fn highest_common_versions_are_selected() {
        let versions = negotiate(&document(&["v1"], &["1"])).expect("compatible");
        assert_eq!(versions.api, 1);
        assert_eq!(versions.gateway, 1);
    }

    #[test]
    fn unknown_majors_are_ignored_when_a_common_one_exists() {
        let versions = negotiate(&document(&["v9", "v1"], &["9", "1"])).expect("compatible");
        assert_eq!(versions.api, 1);
        assert_eq!(versions.gateway, 1);
    }

    #[test]
    fn malformed_versions_do_not_match() {
        let error = negotiate(&document(&["one"], &["v1"])).expect_err("incompatible");
        assert!(matches!(error, ApiError::Incompatible { .. }));
    }

    #[test]
    fn missing_gateway_match_prevents_a_partial_connection() {
        let error = negotiate(&document(&["v1"], &["2"])).expect_err("incompatible");
        match error {
            ApiError::Incompatible {
                nest_api,
                nest_gateway,
            } => {
                assert_eq!(nest_api, vec!["v1"]);
                assert_eq!(nest_gateway, vec!["2"]);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
