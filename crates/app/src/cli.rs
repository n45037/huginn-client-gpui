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

//! Command-line handling that runs before GPUI starts.
//!
//! The desktop app has no required arguments. `--version` and `--help` are
//! deliberately local and side-effect free: they never load configuration,
//! open the cache, read the keychain, or start the event loop.

use std::ffi::OsStr;

/// One process invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Start the desktop application.
    Run,
    /// Print the client and pinned protocol versions.
    Version,
    /// Print usage.
    Help,
}

/// Parses arguments after the program name.
pub fn parse_args<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut selected = None;
    for argument in args {
        let argument = argument
            .as_ref()
            .to_str()
            .ok_or_else(|| "arguments must be valid UTF-8".to_owned())?;
        let command = match argument {
            "-V" | "--version" => Command::Version,
            "-h" | "--help" => Command::Help,
            other => return Err(format!("unknown argument `{other}`; try --help")),
        };
        if selected.replace(command).is_some() {
            return Err("only one command-line argument is allowed; try --help".to_owned());
        }
    }
    Ok(selected.unwrap_or(Command::Run))
}

/// Returns the version banner printed by `--version`.
pub fn version_text() -> String {
    format!(
        "huginn-client {}\nhuginn-protocol {}",
        env!("CARGO_PKG_VERSION"),
        huginn_api::spec_version()
    )
}

/// Returns the usage banner printed by `--help`.
pub fn help_text() -> String {
    "\
Huginn Client — a native desktop client for the Huginn network.

Usage:
  huginn-client             Start the desktop application.
  huginn-client --version   Print the client and protocol versions.
  huginn-client --help      Print this help.

The desktop application reads config.toml and HUGINN_* environment overrides.
See README.md for configuration and docs/release.md for release notes."
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn no_arguments_starts_the_desktop_app() {
        assert_eq!(parse_args(Vec::<OsString>::new()), Ok(Command::Run));
    }

    #[test]
    fn version_flags_are_recognized() {
        assert_eq!(parse_args(["--version"]), Ok(Command::Version));
        assert_eq!(parse_args(["-V"]), Ok(Command::Version));
    }

    #[test]
    fn help_flags_are_recognized() {
        assert_eq!(parse_args(["--help"]), Ok(Command::Help));
        assert_eq!(parse_args(["-h"]), Ok(Command::Help));
    }

    #[test]
    fn unknown_or_repeated_arguments_are_rejected() {
        let error = parse_args(["--wat"]).expect_err("unknown argument");
        assert!(error.contains("unknown argument `--wat`"));
        let error = parse_args(["--help", "--version"]).expect_err("two commands");
        assert!(error.contains("only one"));
    }

    #[test]
    fn version_output_names_the_client_and_protocol() {
        let text = version_text();
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        assert!(text.contains(huginn_api::spec_version()));
        assert!(text.starts_with("huginn-client "));
    }

    #[test]
    fn help_output_lists_the_supported_flags() {
        let text = help_text();
        assert!(text.contains("--version"));
        assert!(text.contains("--help"));
        assert!(text.contains("Start the desktop application"));
    }
}
