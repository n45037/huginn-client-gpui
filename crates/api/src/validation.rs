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

//! Schema-shaped validators for untrusted wire values.
//!
//! These mirror patterns from the pinned snapshot. They are intentionally
//! narrow and return booleans so callers can decide between skipping an
//! optional value and rejecting a required one.

use url::{Host, Url};

const ULID_LEN: usize = 26;
const MAX_REQUEST_ID_LEN: usize = 128;
const MAX_ERROR_CODE_LEN: usize = 64;

/// Whether `value` is a ULID entity ID with `prefix` (for example `nst_`).
pub fn is_entity_id(value: &str, prefix: &str) -> bool {
    let Some(ulid) = value.strip_prefix(prefix) else {
        return false;
    };
    ulid.len() == ULID_LEN && ulid.bytes().all(is_crockford)
}

/// Whether `value` is a nest ID (`nst_` plus a Crockford ULID).
pub fn is_nest_id(value: &str) -> bool {
    is_entity_id(value, "nst_")
}

/// Whether `value` is a user ID (`usr_` plus a Crockford ULID).
pub fn is_user_id(value: &str) -> bool {
    is_entity_id(value, "usr_")
}

/// Whether `value` is a room ID (`rm_` plus a Crockford ULID).
pub fn is_room_id(value: &str) -> bool {
    is_entity_id(value, "rm_")
}

/// Whether `value` is a channel ID (`chn_` plus a Crockford ULID).
pub fn is_channel_id(value: &str) -> bool {
    is_entity_id(value, "chn_")
}

/// Whether `value` is a message ID (`msg_` plus a Crockford ULID).
pub fn is_message_id(value: &str) -> bool {
    is_entity_id(value, "msg_")
}

/// Whether `value` is an attachment ID (`att_` plus a Crockford ULID).
pub fn is_attachment_id(value: &str) -> bool {
    is_entity_id(value, "att_")
}

/// Whether `value` is a role ID (`role_` plus a Crockford ULID).
pub fn is_role_id(value: &str) -> bool {
    is_entity_id(value, "role_")
}

/// Whether `value` is a role color: `#` followed by six hex digits.
pub fn is_role_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether `value` is an unsigned 64-bit permission bitfield in decimal.
pub fn is_permission_text(value: &str) -> bool {
    if value.is_empty() || value.len() > 20 {
        return false;
    }
    if value == "0" {
        return true;
    }
    if value.starts_with('0') {
        return false;
    }
    value.bytes().all(|byte| byte.is_ascii_digit()) && value.parse::<u64>().is_ok()
}

/// Whether `value` matches the open presence-status grammar.
pub fn is_presence_status(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

/// Whether `value` is a reaction emoji key: 1-64 characters with no controls.
pub fn is_reaction_emoji(value: &str) -> bool {
    let count = value.chars().count();
    (1..=64).contains(&count) && !value.chars().any(char::is_control)
}

/// Whether `value` is a public flock listing tag.
pub fn is_tag(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !(1..=32).contains(&bytes.len()) {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .skip(1)
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

/// Whether `value` is an open feature-flag name.
pub fn is_feature_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

/// Whether `value` is unpadded base64url with exactly `length` characters.
pub fn is_base64url_len(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(is_base64url_byte)
}

/// Whether `value` is a raw Ed25519 public key (43 base64url characters).
pub fn is_public_key(value: &str) -> bool {
    is_base64url_len(value, 43)
}

/// Whether `value` is a raw Ed25519 signature (86 base64url characters).
pub fn is_signature(value: &str) -> bool {
    is_base64url_len(value, 86)
}

/// Whether `value` is a 32-byte challenge (43 base64url characters).
pub fn is_challenge(value: &str) -> bool {
    is_base64url_len(value, 43)
}

/// Whether `value` has a `MAJOR.MINOR.PATCH` shape with an optional suffix.
pub fn is_spec_version(value: &str) -> bool {
    let core = value.split_once(['-', '+']).map_or(value, |(core, _)| core);
    let mut parts = core.split('.');
    let (Some(major), Some(minor), Some(patch), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    [major, minor, patch]
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `value` is a REST path version such as `v1`.
pub fn is_api_version(value: &str) -> bool {
    value
        .strip_prefix('v')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `value` is a gateway version such as `1`.
pub fn is_gateway_version(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `value` is a stable error code.
pub fn is_error_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ERROR_CODE_LEN
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Whether `value` is a safe opaque request ID.
pub fn is_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REQUEST_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~'))
}

/// Whether `value` is a valid username in its normalized (lowercase) form.
pub fn is_username(value: &str) -> bool {
    if !(2..=32).contains(&value.len()) {
        return false;
    }
    let bytes = value.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    let Some(last) = bytes.last() else {
        return false;
    };
    is_username_edge(*first)
        && is_username_edge(*last)
        && bytes
            .iter()
            .all(|byte| is_username_edge(*byte) || matches!(byte, b'.' | b'_' | b'-'))
}

/// Whether `value` is a valid display name.
pub fn is_display_name(value: &str) -> bool {
    (1..=64).contains(&value.chars().count())
}

/// Whether `value` is a valid invite code.
pub fn is_invite_code(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Whether a URL is HTTPS, or HTTP on a loopback development host.
pub fn is_secure_or_loopback(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => is_loopback_host(url),
        _ => false,
    }
}

/// Whether a gateway URL uses WSS, or WS on a loopback development host.
pub fn is_secure_websocket_or_loopback(url: &Url) -> bool {
    match url.scheme() {
        "wss" => true,
        "ws" => is_loopback_host(url),
        _ => false,
    }
}

/// Whether the URL host is a loopback name or address.
pub fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

/// Trims and lowercases a username for submission.
pub fn normalize_username(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

fn is_crockford(byte: u8) -> bool {
    byte.is_ascii_digit()
        || matches!(
            byte,
            b'A'..=b'H' | b'J' | b'K' | b'M' | b'N' | b'P'..=b'T' | b'V'..=b'Z'
        )
}

fn is_base64url_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

fn is_username_edge(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_ids_require_the_right_prefix_and_crockford_body() {
        assert!(is_nest_id("nst_01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(is_user_id("usr_01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(!is_user_id("nst_01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(!is_nest_id("nst_01ARZ3NDEKTSV4RRFFQ69G5FAI"));
        assert!(!is_nest_id("nst_short"));
    }

    #[test]
    fn key_and_signature_lengths_are_exact() {
        assert!(is_public_key(&"A".repeat(43)));
        assert!(!is_public_key(&"A".repeat(42)));
        assert!(is_signature(&"A".repeat(86)));
        assert!(!is_signature(&("A".repeat(86) + "=")));
        assert!(is_challenge(&"A".repeat(43)));
    }

    #[test]
    fn versions_follow_the_schema_grammar() {
        assert!(is_spec_version("1.0.0"));
        assert!(is_spec_version("1.0.0-rc.1"));
        assert!(!is_spec_version("1.0"));
        assert!(!is_spec_version("1.0.0.0"));
        assert!(is_api_version("v1"));
        assert!(!is_api_version("1"));
        assert!(is_gateway_version("1"));
        assert!(!is_gateway_version("v1"));
    }

    #[test]
    fn errors_and_request_ids_are_bounded() {
        assert!(is_error_code("not_registered"));
        assert!(!is_error_code("Not_Registered"));
        assert!(!is_error_code("with space"));
        assert!(is_request_id("abc-DEF_123.~"));
        assert!(!is_request_id("has space"));
        assert!(!is_request_id(&"a".repeat(129)));
    }

    #[test]
    fn usernames_follow_the_registration_pattern() {
        assert!(is_username("ada"));
        assert!(is_username("ada.lovelace_1815"));
        assert!(!is_username("a"));
        assert!(!is_username("Ada"));
        assert!(!is_username(".ada"));
        assert!(!is_username("ada."));
        assert!(!is_username("ada lovelace"));
        assert!(!is_username("ada-lovelace-"));
    }

    #[test]
    fn display_names_count_characters() {
        assert!(is_display_name("Ada"));
        assert!(is_display_name("Ада"));
        assert!(!is_display_name(""));
        assert!(!is_display_name(&"a".repeat(65)));
    }

    #[test]
    fn role_colors_permissions_and_presence_are_validated() {
        assert!(is_role_id("role_01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(!is_role_id("usr_01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(is_role_color("#3BA55D"));
        assert!(is_role_color("#aabbcc"));
        assert!(!is_role_color("3BA55D"));
        assert!(!is_role_color("#3BA55"));
        assert!(!is_role_color("#3BA55G"));
        assert!(is_permission_text("0"));
        assert!(is_permission_text("1106"));
        assert!(is_permission_text("18446744073709551615"));
        assert!(!is_permission_text("01"));
        assert!(!is_permission_text("18446744073709551616"));
        assert!(!is_permission_text("-1"));
        assert!(is_presence_status("online"));
        assert!(is_presence_status("dnd"));
        assert!(is_presence_status("in_voice"));
        assert!(!is_presence_status("Online"));
        assert!(!is_presence_status(""));
        assert!(!is_presence_status(&"a".repeat(33)));

        assert!(is_reaction_emoji("👍"));
        assert!(is_reaction_emoji("👍️"));
        assert!(!is_reaction_emoji(""));
        assert!(!is_reaction_emoji(&"a".repeat(65)));
        assert!(!is_reaction_emoji("bad\nemoji"));
        assert!(is_tag("gaming"));
        assert!(is_tag("2d-art"));
        assert!(!is_tag("Gaming"));
        assert!(!is_tag("-gaming"));
        assert!(!is_tag(""));
        assert!(is_feature_name("voice"));
        assert!(is_feature_name("flock_registration"));
        assert!(!is_feature_name("Voice"));
        assert!(!is_feature_name("voice-room"));
        assert!(!is_feature_name(""));
    }

    #[test]
    fn invite_codes_are_url_safe() {
        assert!(is_invite_code("abc_DEF-123"));
        assert!(!is_invite_code(""));
        assert!(!is_invite_code("abc def"));
    }

    #[test]
    fn http_is_only_secure_on_loopback() {
        let loopback = Url::parse("http://127.0.0.1:8080").expect("url");
        let localhost = Url::parse("http://localhost:8080").expect("url");
        let remote = Url::parse("http://nest.example.test").expect("url");
        let https = Url::parse("https://nest.example.test").expect("url");
        assert!(is_secure_or_loopback(&loopback));
        assert!(is_secure_or_loopback(&localhost));
        assert!(!is_secure_or_loopback(&remote));
        assert!(is_secure_or_loopback(&https));
    }
}
