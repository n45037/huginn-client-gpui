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

//! The canonical authentication byte string.
//!
//! The pinned spec fixes these bytes exactly:
//!
//! ```text
//! HUGINN-AUTH-V1\n<nest_id>\n<challenge>
//! ```
//!
//! Each `\n` is one LF byte and there is no trailing newline. The challenge is
//! the ASCII base64url string from the server, not its decoded bytes.

/// The literal prefix signed for every v1 authentication challenge.
pub const AUTH_PREFIX: &str = "HUGINN-AUTH-V1";

/// Builds the canonical UTF-8 bytes signed for a v1 authentication challenge.
///
/// `nest_id` and `challenge` must come from a validated challenge response.
/// Callers that accept untrusted values must reject embedded line feeds before
/// calling this function.
pub fn canonical_auth_bytes(nest_id: &str, challenge: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(AUTH_PREFIX.len() + nest_id.len() + challenge.len() + 2);
    bytes.extend_from_slice(AUTH_PREFIX.as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(nest_id.as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(challenge.as_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEST_ID: &str = "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const CHALLENGE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn canonical_bytes_have_lf_separators_and_no_trailing_newline() {
        let bytes = canonical_auth_bytes(NEST_ID, CHALLENGE);
        let text = String::from_utf8(bytes).expect("canonical bytes are UTF-8");
        assert_eq!(text, format!("HUGINN-AUTH-V1\n{NEST_ID}\n{CHALLENGE}"));
        assert!(!text.ends_with('\n'));
        assert_eq!(text.lines().count(), 3);
    }

    #[test]
    fn canonical_bytes_use_the_challenge_string_not_decoded_bytes() {
        let bytes = canonical_auth_bytes(NEST_ID, CHALLENGE);
        assert!(bytes.ends_with(CHALLENGE.as_bytes()));
        assert_eq!(CHALLENGE.len(), 43);
    }
}
