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

//! Gateway v1 frames.
//!
//! The handshake is `HELLO` → `IDENTIFY` → `READY`. Heartbeats are
//! bidirectional, and `DISPATCH` carries one sequenced event. The envelope is
//! open: unknown server opcodes and fields are ignored, but known frames are
//! validated before the client acts on them.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroize;

use super::{common::Timestamp, user::UserSummary, voice::VoiceSignal};
use crate::{error::ApiError, validation::is_gateway_version};

/// A bearer token used by the gateway.
///
/// Access and resume tokens are opaque secrets. The type redacts its
/// [`fmt::Debug`] output and zeroizes the value on drop.
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct GatewayToken(String);

impl GatewayToken {
    /// Wraps a token value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The raw token. Never log or display the result.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Rejects tokens outside the schema's 16–4096 byte range.
    pub fn validate(&self) -> Result<(), ApiError> {
        if (16..=4096).contains(&self.0.len()) {
            Ok(())
        } else {
            Err(ApiError::Decode(
                "gateway token has an invalid length".to_owned(),
            ))
        }
    }
}

impl Clone for GatewayToken {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl fmt::Debug for GatewayToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

impl Drop for GatewayToken {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// `HELLO` payload: version, heartbeat policy, payload limit, resume window.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HelloPayload {
    /// Gateway version the server prefers.
    pub gateway_version: String,
    /// Interval at which the server sends `HEARTBEAT`, in milliseconds.
    pub heartbeat_interval_ms: u64,
    /// Time the server waits for a client acknowledgement, in milliseconds.
    pub heartbeat_timeout_ms: u64,
    /// Maximum JSON text-frame size the server accepts.
    pub max_payload_bytes: usize,
    /// How long a resume token remains usable. Zero disables resume.
    pub resume_window_ms: u64,
    /// Server clock for diagnostics and coarse skew detection.
    pub server_time: Timestamp,
}

impl HelloPayload {
    /// Validates the advertised policy against the schema.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_gateway_version(&self.gateway_version) {
            return Err(ApiError::Decode(
                "HELLO.gateway_version is invalid".to_owned(),
            ));
        }
        if self.heartbeat_interval_ms < 1000 || self.heartbeat_timeout_ms < 1000 {
            return Err(ApiError::Decode(
                "HELLO heartbeat policy is below 1000 ms".to_owned(),
            ));
        }
        if self.max_payload_bytes < 1024 {
            return Err(ApiError::Decode(
                "HELLO.max_payload_bytes is below 1024".to_owned(),
            ));
        }
        self.server_time
            .parse()
            .map_err(|_| ApiError::Decode("HELLO.server_time is invalid".to_owned()))?;
        Ok(())
    }
}

/// `IDENTIFY` payload: access token, selected version, capabilities, resume.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IdentifyPayload {
    /// REST access token. Never log or display.
    pub token: GatewayToken,
    /// Exact gateway version selected by the client.
    pub gateway_version: String,
    /// Optional client capability identifiers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// Token from a previous `READY`, when resuming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_token: Option<GatewayToken>,
}

impl IdentifyPayload {
    /// Builds an identify payload for a fresh or resumed session.
    pub fn new(token: impl Into<String>, gateway_version: impl Into<String>) -> Self {
        Self {
            token: GatewayToken::new(token),
            gateway_version: gateway_version.into(),
            capabilities: Vec::new(),
            resume_token: None,
        }
    }

    /// Adds advisory capability identifiers.
    pub fn with_capabilities(mut self, capabilities: Vec<String>) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// Adds a resume token.
    pub fn with_resume_token(mut self, token: impl Into<String>) -> Self {
        self.resume_token = Some(GatewayToken::new(token));
        self
    }

    /// Validates required fields and capability identifiers.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.token.validate()?;
        if !is_gateway_version(&self.gateway_version) {
            return Err(ApiError::Decode(
                "IDENTIFY.gateway_version is invalid".to_owned(),
            ));
        }
        if let Some(resume) = &self.resume_token {
            resume.validate()?;
        }
        if self.capabilities.len() > 64 {
            return Err(ApiError::Decode(
                "IDENTIFY.capabilities exceeds 64 entries".to_owned(),
            ));
        }
        for capability in &self.capabilities {
            if !is_capability(capability) {
                return Err(ApiError::Decode(
                    "IDENTIFY.capabilities contains an invalid identifier".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// `READY` payload: authenticated user, negotiated session, and resume state.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReadyPayload {
    /// Negotiated gateway version.
    pub gateway_version: String,
    /// Opaque session identifier for diagnostics. Not a credential.
    pub session_id: String,
    /// True when the supplied resume token was accepted.
    pub resumed: bool,
    /// Token to present on the next connection.
    pub resume_token: GatewayToken,
    /// Expiry of the resume token.
    pub resume_expires_at: Timestamp,
    /// Heartbeat interval fixed for this connection.
    pub heartbeat_interval_ms: u64,
    /// Heartbeat acknowledgement timeout fixed for this connection.
    pub heartbeat_timeout_ms: u64,
    /// Highest sequence applied to the user when `READY` was produced.
    pub last_seq: u64,
    /// The authenticated user.
    pub user: UserSummary,
}

impl ReadyPayload {
    /// Validates identity, session, token, and timing fields.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_gateway_version(&self.gateway_version) {
            return Err(ApiError::Decode(
                "READY.gateway_version is invalid".to_owned(),
            ));
        }
        if !(16..=128).contains(&self.session_id.len())
            || !self.session_id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-')
            })
        {
            return Err(ApiError::Decode("READY.session_id is invalid".to_owned()));
        }
        self.resume_token.validate()?;
        self.resume_expires_at
            .parse()
            .map_err(|_| ApiError::Decode("READY.resume_expires_at is invalid".to_owned()))?;
        if self.heartbeat_interval_ms < 1000 || self.heartbeat_timeout_ms < 1000 {
            return Err(ApiError::Decode(
                "READY heartbeat policy is below 1000 ms".to_owned(),
            ));
        }
        self.user.validate()?;
        Ok(())
    }
}

/// `HEARTBEAT` payload. At least one field must be present.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct HeartbeatPayload {
    /// Latest sequence known to the sender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// Highest sequence processed by the client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ack_seq: Option<u64>,
}

impl HeartbeatPayload {
    /// Builds a client acknowledgement.
    pub fn acknowledgement(seq: u64) -> Self {
        Self {
            seq: None,
            ack_seq: Some(seq),
        }
    }

    /// Rejects a heartbeat with neither field.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.seq.is_none() && self.ack_seq.is_none() {
            return Err(ApiError::Decode(
                "HEARTBEAT must carry seq or ack_seq".to_owned(),
            ));
        }
        Ok(())
    }
}

/// `DISPATCH` payload: event name and its open event-specific data.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct DispatchPayload {
    /// Namespaced event type such as `message.create`.
    pub event: String,
    /// Event payload. Shape depends on `event`.
    pub data: Value,
}

impl DispatchPayload {
    /// Validates the event name and that `data` is a JSON object.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_event_name(&self.event) {
            return Err(ApiError::Decode("DISPATCH.event is invalid".to_owned()));
        }
        if !self.data.is_object() {
            return Err(ApiError::Decode(
                "DISPATCH.data must be an object".to_owned(),
            ));
        }
        Ok(())
    }
}

/// A server-to-client frame.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "op")]
pub enum GatewayMessage {
    /// Version, heartbeat policy, and limits.
    #[serde(rename = "HELLO")]
    Hello {
        /// Hello payload.
        d: HelloPayload,
    },
    /// Authenticated session and resume state.
    #[serde(rename = "READY")]
    Ready {
        /// Ready payload.
        d: ReadyPayload,
    },
    /// Liveness and sequence acknowledgement.
    #[serde(rename = "HEARTBEAT")]
    Heartbeat {
        /// Heartbeat payload.
        d: HeartbeatPayload,
    },
    /// One sequenced event.
    #[serde(rename = "DISPATCH")]
    Dispatch {
        /// Monotonic sequence for this user's stream.
        seq: u64,
        /// Event envelope.
        d: DispatchPayload,
    },
    /// Unsequenced voice signaling.
    #[serde(rename = "VOICE_SIGNAL")]
    VoiceSignal {
        /// Signal payload.
        d: VoiceSignal,
    },
    /// An opcode this client does not know. It is ignored.
    #[serde(other)]
    Unknown,
}

/// A client-to-server frame.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "op")]
pub enum GatewayClientMessage {
    /// Authenticate and select a version.
    #[serde(rename = "IDENTIFY")]
    Identify {
        /// Identify payload.
        d: IdentifyPayload,
    },
    /// Acknowledge a server heartbeat.
    #[serde(rename = "HEARTBEAT")]
    Heartbeat {
        /// Heartbeat payload.
        d: HeartbeatPayload,
    },
    /// Voice signaling.
    #[serde(rename = "VOICE_SIGNAL")]
    VoiceSignal {
        /// Signal payload.
        d: VoiceSignal,
    },
}

impl GatewayClientMessage {
    /// Builds an `IDENTIFY` frame.
    pub fn identify(payload: IdentifyPayload) -> Self {
        Self::Identify { d: payload }
    }

    /// Builds a heartbeat acknowledgement.
    pub fn heartbeat_ack(seq: u64) -> Self {
        Self::Heartbeat {
            d: HeartbeatPayload::acknowledgement(seq),
        }
    }

    /// Builds a voice signal frame.
    pub fn voice_signal(signal: VoiceSignal) -> Self {
        Self::VoiceSignal { d: signal }
    }

    /// Serializes the frame as one JSON text frame.
    pub fn to_json(&self) -> Result<String, ApiError> {
        serde_json::to_string(self)
            .map_err(|_| ApiError::Decode("gateway frame could not be encoded".to_owned()))
    }
}

fn is_capability(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

fn is_event_name(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 || !value.contains('.') {
        return false;
    }
    value.split('.').all(|part| {
        let mut bytes = part.bytes();
        let Some(first) = bytes.next() else {
            return false;
        };
        first.is_ascii_lowercase()
            && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> Value {
        serde_json::json!({
            "id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "display_name": "Ada",
            "avatar_url": null,
            "created_at": "2026-12-09T12:00:00.000Z"
        })
    }

    fn hello_json() -> Value {
        serde_json::json!({
            "op": "HELLO",
            "d": {
                "gateway_version": "1",
                "heartbeat_interval_ms": 45000,
                "heartbeat_timeout_ms": 30000,
                "max_payload_bytes": 1048576,
                "resume_window_ms": 300000,
                "server_time": "2026-12-09T12:00:00.000Z"
            }
        })
    }

    fn ready_json() -> Value {
        serde_json::json!({
            "op": "READY",
            "d": {
                "gateway_version": "1",
                "session_id": "session_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "resumed": false,
                "resume_token": "resume-token-0123456789",
                "resume_expires_at": "2026-12-09T12:05:00.000Z",
                "heartbeat_interval_ms": 45000,
                "heartbeat_timeout_ms": 30000,
                "last_seq": 42,
                "user": user()
            }
        })
    }

    #[test]
    fn hello_parses_and_validates() {
        let message: GatewayMessage = serde_json::from_value(hello_json()).expect("parse");
        match message {
            GatewayMessage::Hello { d } => {
                assert_eq!(d.gateway_version, "1");
                assert_eq!(d.heartbeat_interval_ms, 45000);
                assert!(d.validate().is_ok());
            }
            other => panic!("unexpected message: {other:?}"),
        }
    }

    #[test]
    fn unknown_fields_and_opcodes_are_ignored() {
        let mut hello = hello_json();
        hello["extra"] = serde_json::json!(true);
        hello["d"]["extra"] = serde_json::json!("ignored");
        let message: GatewayMessage = serde_json::from_value(hello).expect("parse");
        assert!(matches!(message, GatewayMessage::Hello { .. }));

        let unknown: GatewayMessage =
            serde_json::from_value(serde_json::json!({"op": "FUTURE", "d": {"x": 1}}))
                .expect("parse");
        assert_eq!(unknown, GatewayMessage::Unknown);
    }

    #[test]
    fn ready_parses_and_redacts_the_resume_token() {
        let message: GatewayMessage = serde_json::from_value(ready_json()).expect("parse");
        let debug = format!("{message:?}");
        assert!(!debug.contains("resume-token-0123456789"));
        match message {
            GatewayMessage::Ready { d } => {
                assert_eq!(d.last_seq, 42);
                assert!(!d.resumed);
                assert!(d.validate().is_ok());
            }
            other => panic!("unexpected message: {other:?}"),
        }
    }

    #[test]
    fn ready_rejects_invalid_session_and_token_values() {
        let mut ready = ready_json();
        ready["d"]["session_id"] = serde_json::json!("short");
        let message: GatewayMessage = serde_json::from_value(ready).expect("parse");
        let GatewayMessage::Ready { d } = message else {
            panic!("expected READY")
        };
        assert!(d.validate().is_err());

        let mut ready = ready_json();
        ready["d"]["resume_token"] = serde_json::json!("short");
        let message: GatewayMessage = serde_json::from_value(ready).expect("parse");
        let GatewayMessage::Ready { d } = message else {
            panic!("expected READY")
        };
        assert!(d.validate().is_err());
    }

    #[test]
    fn heartbeat_requires_at_least_one_field() {
        let empty: HeartbeatPayload = serde_json::from_value(serde_json::json!({})).expect("parse");
        assert!(empty.validate().is_err());

        let server: HeartbeatPayload =
            serde_json::from_value(serde_json::json!({"seq": 9})).expect("parse");
        assert!(server.validate().is_ok());

        let ack = HeartbeatPayload::acknowledgement(9);
        assert_eq!(ack.ack_seq, Some(9));
        assert!(ack.validate().is_ok());
    }

    #[test]
    fn dispatch_validates_event_names_and_object_data() {
        let payload = DispatchPayload {
            event: "message.create".to_owned(),
            data: serde_json::json!({"message_id": "msg_1"}),
        };
        assert!(payload.validate().is_ok());

        for event in ["message", "Message.create", "message.Create", ""] {
            let payload = DispatchPayload {
                event: event.to_owned(),
                data: serde_json::json!({}),
            };
            assert!(payload.validate().is_err(), "{event}");
        }

        let payload = DispatchPayload {
            event: "message.create".to_owned(),
            data: serde_json::json!([1]),
        };
        assert!(payload.validate().is_err());
    }

    #[test]
    fn identify_serializes_the_required_and_optional_fields() {
        let payload = IdentifyPayload::new("access-token-0123456789", "1")
            .with_capabilities(vec!["media.v1".to_owned()])
            .with_resume_token("resume-token-0123456789");
        assert!(payload.validate().is_ok());

        let frame = GatewayClientMessage::identify(payload);
        let value = serde_json::to_value(&frame).expect("serialize");
        assert_eq!(value["op"], "IDENTIFY");
        assert_eq!(value["d"]["token"], "access-token-0123456789");
        assert_eq!(value["d"]["gateway_version"], "1");
        assert_eq!(value["d"]["capabilities"][0], "media.v1");
        assert_eq!(value["d"]["resume_token"], "resume-token-0123456789");
        assert!(!format!("{frame:?}").contains("access-token-0123456789"));
    }

    #[test]
    fn identify_rejects_bad_capabilities_and_tokens() {
        let payload = IdentifyPayload::new("short", "1");
        assert!(payload.validate().is_err());

        let payload = IdentifyPayload::new("access-token-0123456789", "v1");
        assert!(payload.validate().is_err());

        let payload = IdentifyPayload::new("access-token-0123456789", "1")
            .with_capabilities(vec!["Media V1".to_owned()]);
        assert!(payload.validate().is_err());
    }

    #[test]
    fn heartbeat_ack_serializes_as_a_client_heartbeat() {
        let frame = GatewayClientMessage::heartbeat_ack(17);
        let value = serde_json::to_value(&frame).expect("serialize");
        assert_eq!(value["op"], "HEARTBEAT");
        assert_eq!(value["d"]["ack_seq"], 17);
        assert!(value["d"].get("seq").is_none());
    }

    #[test]
    fn gateway_token_debug_is_redacted() {
        let token = GatewayToken::new("access-token-0123456789");
        assert_eq!(format!("{token:?}"), "[REDACTED]");
    }

    #[test]
    fn voice_signal_frames_round_trip_and_redact_sdp() {
        let signal = VoiceSignal::offer(
            "test-only-voice-session-0001",
            "negotiation-0001",
            "v=0\r\n",
        );
        assert!(signal.validate().is_ok());
        let frame = GatewayClientMessage::voice_signal(signal.clone());
        let value = serde_json::to_value(&frame).expect("serialize");
        assert_eq!(value["op"], "VOICE_SIGNAL");
        assert_eq!(value["d"]["type"], "offer");

        let parsed: GatewayMessage = serde_json::from_value(value).expect("parse");
        match parsed {
            GatewayMessage::VoiceSignal { d } => assert_eq!(d, signal),
            other => panic!("unexpected message: {other:?}"),
        }
        assert!(!format!("{frame:?}").contains("v=0"));
    }
}
