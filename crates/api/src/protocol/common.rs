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

//! Shared wire types.

use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

/// An RFC 3339 timestamp from the wire.
///
/// The spec emits millisecond UTC timestamps, but clients parse the general
/// RFC 3339 grammar so a future relaxation does not break them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(String);

impl Timestamp {
    /// Wraps a timestamp string.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The original wire string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parses the timestamp as an absolute instant.
    pub fn parse(&self) -> Result<OffsetDateTime, time::error::Parse> {
        OffsetDateTime::parse(self.0.trim(), &Rfc3339)
    }

    /// Whether the timestamp is in the past relative to `now`.
    pub fn is_past(&self, now: OffsetDateTime) -> bool {
        self.parse().is_ok_and(|instant| instant <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_millisecond_utc_timestamps() {
        let timestamp = Timestamp::new("2026-12-08T12:00:00.000Z");
        assert!(timestamp.parse().is_ok());
    }

    #[test]
    fn parses_general_rfc3339_offsets() {
        let timestamp = Timestamp::new("2026-12-08T13:00:00.000+01:00");
        assert!(timestamp.parse().is_ok());
    }

    #[test]
    fn rejects_non_timestamps() {
        let timestamp = Timestamp::new("tomorrow");
        assert!(timestamp.parse().is_err());
    }
}
