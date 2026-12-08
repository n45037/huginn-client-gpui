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

//! `tracing` initialization.
//!
//! Logs go to stderr only. Callers are responsible for never passing private
//! keys, access tokens, recovery phrases, or message contents to a log macro.

use thiserror::Error;
use tracing_subscriber::{filter::EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

/// Logging setup errors surfaced at startup.
#[derive(Debug, Error)]
pub enum LoggingError {
    /// The configured filter is not a valid `tracing` environment filter.
    #[error("invalid log filter {filter:?}: {source}")]
    InvalidFilter {
        /// The rejected filter string.
        filter: String,
        /// The parser error.
        source: tracing_subscriber::filter::ParseError,
    },

    /// A global subscriber was already installed.
    #[error("a tracing subscriber is already installed: {0}")]
    AlreadyInitialized(String),
}

/// Builds a filter without installing a subscriber.
///
/// Split from [`init`] so the parsing and failure path are testable in a
/// process that already has a test subscriber.
pub fn build_filter(filter: &str) -> Result<EnvFilter, LoggingError> {
    EnvFilter::try_new(filter).map_err(|source| LoggingError::InvalidFilter {
        filter: filter.to_owned(),
        source,
    })
}

/// Installs the stderr `tracing` subscriber.
pub fn init(filter: &str) -> Result<(), LoggingError> {
    let filter = build_filter(filter)?;
    tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(std::io::stderr),
        )
        .try_init()
        .map_err(|error| LoggingError::AlreadyInitialized(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_filters_are_accepted() {
        for filter in ["info", "warn", "debug", "huginn_gateway=debug,info"] {
            assert!(build_filter(filter).is_ok(), "rejected {filter}");
        }
    }

    #[test]
    fn malformed_filters_are_rejected() {
        let error = build_filter("this is not a filter=bad.thing").expect_err("must fail");
        assert!(matches!(error, LoggingError::InvalidFilter { .. }));
    }
}
