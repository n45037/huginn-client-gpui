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

//! Voice REST and `VOICE_SIGNAL` types.
//!
//! The pinned media document is normative. Provider credentials, SDP bodies,
//! and ICE candidates are sensitive and are redacted from `Debug` output.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    error::ApiError,
    validation::{is_channel_id, is_user_id},
};

/// Capability advertised in `IDENTIFY` when the client implements media v1.
pub const MEDIA_CAPABILITY: &str = "media.v1";

/// One `RTCIceServer` entry.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IceServer {
    /// STUN or TURN URLs.
    pub urls: Vec<String>,
    /// TURN username, required when a URL is `turn:` or `turns:`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// TURN credential, required when a URL is `turn:` or `turns:`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

impl fmt::Debug for IceServer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IceServer")
            .field("urls", &self.urls)
            .field("username", &self.username)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl IceServer {
    /// Validates URLs and the TURN credential pairing rule.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.urls.is_empty() || self.urls.len() > 8 {
            return Err(ApiError::Decode(
                "ice_server.urls must contain 1 to 8 entries".to_owned(),
            ));
        }
        let mut seen = Vec::with_capacity(self.urls.len());
        let mut needs_turn_credentials = false;
        for url in &self.urls {
            if !(8..=2048).contains(&url.len())
                || url
                    .chars()
                    .any(|value| value.is_control() || value.is_whitespace())
                || !(url.starts_with("stun:")
                    || url.starts_with("stuns:")
                    || url.starts_with("turn:")
                    || url.starts_with("turns:"))
            {
                return Err(ApiError::Decode("ice_server URL is invalid".to_owned()));
            }
            if url.starts_with("turn:") || url.starts_with("turns:") {
                needs_turn_credentials = true;
            }
            if seen.contains(&url.as_str()) {
                return Err(ApiError::Decode(
                    "ice_server.urls contains a duplicate".to_owned(),
                ));
            }
            seen.push(url.as_str());
        }
        if needs_turn_credentials
            && (self
                .username
                .as_ref()
                .is_none_or(|value| !(1..=512).contains(&value.len()))
                || self
                    .credential
                    .as_ref()
                    .is_none_or(|value| !(1..=2048).contains(&value.len())))
        {
            return Err(ApiError::Decode(
                "TURN ICE servers require a username and credential".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Opus codec policy advertised by the nest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpusPolicy {
    /// Sample rate; v1 requires 48000.
    pub sample_rate_hz: u32,
    /// Channel count, 1 or 2.
    pub channels: u8,
    /// Frame duration in milliseconds.
    pub frame_duration_ms: u16,
    /// Maximum bitrate in bits per second.
    pub max_bitrate_bps: u32,
    /// Whether discontinuous transmission is allowed.
    pub dtx: bool,
    /// Whether in-band FEC is enabled.
    pub fec: bool,
}

impl OpusPolicy {
    /// Validates the pinned Opus policy fields.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.sample_rate_hz != 48_000
            || !matches!(self.channels, 1 | 2)
            || !matches!(self.frame_duration_ms, 10 | 20 | 40 | 60)
            || !(6_000..=510_000).contains(&self.max_bitrate_bps)
        {
            return Err(ApiError::Decode(
                "voice media Opus policy is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Codec and capacity policy for a voice session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceMediaPolicy {
    /// Ordered audio codec names; must contain `opus`.
    pub audio_codecs: Vec<String>,
    /// Ordered video codec names; empty when video is unavailable.
    pub video_codecs: Vec<String>,
    /// Opus parameters.
    pub opus: OpusPolicy,
    /// SFU capacity.
    pub max_participants: u32,
}

impl VoiceMediaPolicy {
    /// Validates codec names and policy bounds.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.audio_codecs.is_empty()
            || self.audio_codecs.len() > 16
            || !self.audio_codecs.iter().any(|codec| codec == "opus")
        {
            return Err(ApiError::Decode(
                "voice media audio_codecs is invalid".to_owned(),
            ));
        }
        if self.video_codecs.len() > 16 {
            return Err(ApiError::Decode(
                "voice media video_codecs is invalid".to_owned(),
            ));
        }
        for codec in self.audio_codecs.iter().chain(self.video_codecs.iter()) {
            if codec.is_empty()
                || codec.len() > 32
                || !codec.bytes().all(|value| {
                    value.is_ascii_lowercase()
                        || value.is_ascii_digit()
                        || matches!(value, b'.' | b'_' | b'-')
                })
            {
                return Err(ApiError::Decode(
                    "voice media codec name is invalid".to_owned(),
                ));
            }
        }
        if !(2..=1000).contains(&self.max_participants) {
            return Err(ApiError::Decode(
                "voice media max_participants is invalid".to_owned(),
            ));
        }
        self.opus.validate()
    }
}

/// One member's lasting voice roster record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceState {
    /// Voice or video channel ID, or null after leaving.
    pub channel_id: Option<String>,
    /// Member user ID.
    pub user_id: String,
    /// Whether the member muted their own microphone.
    pub self_mute: bool,
    /// Whether the member deafened incoming audio.
    pub self_deaf: bool,
    /// Whether a moderator muted the member.
    pub server_mute: bool,
    /// Whether a moderator deafened the member.
    pub server_deaf: bool,
    /// Opaque active session ID, omitted when the member is not in voice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_session_id: Option<String>,
    /// Whether the member is publishing a camera track.
    #[serde(default)]
    pub self_video: bool,
    /// Whether the member is publishing a screen track.
    #[serde(default)]
    pub self_stream: bool,
}

impl VoiceState {
    /// Validates IDs, session consistency, and optional fields.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "voice state user_id is invalid".to_owned(),
            ));
        }
        match &self.channel_id {
            Some(channel_id) if is_channel_id(channel_id) => {}
            Some(_) => {
                return Err(ApiError::Decode(
                    "voice state channel_id is invalid".to_owned(),
                ));
            }
            None => {}
        }
        if let Some(session_id) = &self.voice_session_id {
            if !is_voice_session_id(session_id) {
                return Err(ApiError::Decode(
                    "voice state voice_session_id is invalid".to_owned(),
                ));
            }
            if self.channel_id.is_none() {
                return Err(ApiError::Decode(
                    "voice state cannot carry a session ID after leaving".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// Advisory `voice.speaking` transition event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSpeakingEvent {
    /// Voice or video channel ID.
    pub channel_id: String,
    /// Member user ID.
    pub user_id: String,
    /// True when speaking started.
    pub speaking: bool,
}

impl VoiceSpeakingEvent {
    /// Validates the channel and user IDs.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_channel_id(&self.channel_id) {
            return Err(ApiError::Decode(
                "voice speaking channel_id is invalid".to_owned(),
            ));
        }
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "voice speaking user_id is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Current roster for one voice channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceRoster {
    /// Voice or video channel ID.
    pub channel_id: String,
    /// Connected members; present even when empty.
    pub participants: Vec<VoiceState>,
}

impl VoiceRoster {
    /// Validates the channel and every participant.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_channel_id(&self.channel_id) {
            return Err(ApiError::Decode(
                "voice roster channel_id is invalid".to_owned(),
            ));
        }
        if self.participants.len() > 1000 {
            return Err(ApiError::Decode(
                "voice roster has too many participants".to_owned(),
            ));
        }
        for participant in &self.participants {
            participant.validate()?;
            if participant.channel_id.as_deref() != Some(self.channel_id.as_str()) {
                return Err(ApiError::Decode(
                    "voice roster participant belongs to another channel".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// Optional join flags; omitted values default to false.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceJoinRequest {
    /// Start with the microphone muted.
    pub self_mute: bool,
    /// Start with incoming audio deafened.
    pub self_deaf: bool,
    /// Start publishing a camera track.
    pub self_video: bool,
    /// Start publishing a screen track.
    pub self_stream: bool,
}

impl VoiceJoinRequest {
    /// A request with all flags false.
    pub fn new() -> Self {
        Self::default()
    }
}

/// Request body for a self voice-state update.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceUpdateRequest {
    /// Mute or unmute the microphone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_mute: Option<bool>,
    /// Deafen or undeafen incoming audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_deaf: Option<bool>,
    /// Enable or disable the camera track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_video: Option<bool>,
    /// Enable or disable the screen track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_stream: Option<bool>,
}

impl VoiceUpdateRequest {
    /// Validates that at least one flag is present.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.self_mute.is_none()
            && self.self_deaf.is_none()
            && self.self_video.is_none()
            && self.self_stream.is_none()
        {
            return Err(ApiError::InvalidRequest {
                reason: "a voice update needs at least one field".to_owned(),
            });
        }
        Ok(())
    }
}

/// Moderator request for another member's voice state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceModerationRequest {
    /// Stop or resume forwarding the target's audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_mute: Option<bool>,
    /// Stop or resume sending other participants' audio to the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_deaf: Option<bool>,
}

impl VoiceModerationRequest {
    /// Validates that at least one flag is present.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.server_mute.is_none() && self.server_deaf.is_none() {
            return Err(ApiError::InvalidRequest {
                reason: "a voice moderation request needs at least one field".to_owned(),
            });
        }
        Ok(())
    }
}

/// Result of joining a voice channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSession {
    /// Opaque session identifier; invalidated by a new join or move.
    pub voice_session_id: String,
    /// Voice or video channel ID.
    pub channel_id: String,
    /// The authenticated user.
    pub user_id: String,
    /// Whether the member muted their own microphone.
    pub self_mute: bool,
    /// Whether the member deafened incoming audio.
    pub self_deaf: bool,
    /// Whether the member is publishing a camera track.
    pub self_video: bool,
    /// Whether the member is publishing a screen track.
    pub self_stream: bool,
    /// Whether a moderator muted the member.
    pub server_mute: bool,
    /// Whether a moderator deafened the member.
    pub server_deaf: bool,
    /// Whether the client is the polite peer.
    pub polite: bool,
    /// ICE servers for this session.
    pub ice_servers: Vec<IceServer>,
    /// Codec and capacity policy.
    pub media: VoiceMediaPolicy,
    /// Roster after the join, including the caller.
    pub participants: Vec<VoiceState>,
}

impl VoiceSession {
    /// Validates every session, ICE, media, and roster field.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_voice_session_id(&self.voice_session_id) {
            return Err(ApiError::Decode("voice session ID is invalid".to_owned()));
        }
        if !is_channel_id(&self.channel_id) {
            return Err(ApiError::Decode(
                "voice session channel_id is invalid".to_owned(),
            ));
        }
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "voice session user_id is invalid".to_owned(),
            ));
        }
        if self.ice_servers.len() > 16 {
            return Err(ApiError::Decode(
                "voice session has too many ICE servers".to_owned(),
            ));
        }
        for server in &self.ice_servers {
            server.validate()?;
        }
        self.media.validate()?;
        if self.participants.len() > 1000 {
            return Err(ApiError::Decode(
                "voice session has too many participants".to_owned(),
            ));
        }
        for participant in &self.participants {
            participant.validate()?;
            if participant.channel_id.as_deref() != Some(self.channel_id.as_str()) {
                return Err(ApiError::Decode(
                    "voice session participant belongs to another channel".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// ICE candidate attribute and its SDP position.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceCandidate {
    /// Candidate attribute string without the `a=` prefix.
    pub candidate: String,
    /// SDP media ID, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<String>,
    /// SDP media line index, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mline_index: Option<u8>,
    /// ICE username fragment, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username_fragment: Option<String>,
}

impl fmt::Debug for VoiceCandidate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VoiceCandidate")
            .field("candidate", &"<redacted>")
            .field("sdp_mid", &self.sdp_mid)
            .field("sdp_mline_index", &self.sdp_mline_index)
            .field("username_fragment", &"<redacted>")
            .finish()
    }
}

impl VoiceCandidate {
    /// Validates the candidate and optional SDP position fields.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.candidate.is_empty()
            || self.candidate.len() > 2048
            || self.candidate.chars().any(char::is_control)
        {
            return Err(ApiError::Decode(
                "voice candidate string is invalid".to_owned(),
            ));
        }
        if self
            .sdp_mid
            .as_ref()
            .is_some_and(|value| value.len() > 64 || value.chars().any(char::is_control))
        {
            return Err(ApiError::Decode(
                "voice candidate sdp_mid is invalid".to_owned(),
            ));
        }
        if self
            .username_fragment
            .as_ref()
            .is_some_and(|value| value.len() > 256 || value.chars().any(char::is_control))
        {
            return Err(ApiError::Decode(
                "voice candidate username_fragment is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// One `VOICE_SIGNAL` payload.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSignal {
    /// Active voice session ID.
    pub voice_session_id: String,
    /// `offer`, `answer`, `ice`, or `error`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Opaque negotiation identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negotiation_id: Option<String>,
    /// SDP body for offers and answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp: Option<String>,
    /// ICE candidate, or `Some(None)` for end-of-candidates.
    #[serde(
        default,
        deserialize_with = "deserialize_candidate",
        skip_serializing_if = "Option::is_none"
    )]
    pub candidate: Option<Option<VoiceCandidate>>,
    /// Machine-readable error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Human-readable error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Whether the session is over after an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatal: Option<bool>,
}

impl fmt::Debug for VoiceSignal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VoiceSignal")
            .field("voice_session_id", &self.voice_session_id)
            .field("kind", &self.kind)
            .field("negotiation_id", &self.negotiation_id)
            .field("sdp", &self.sdp.as_ref().map(|_| "<redacted>"))
            .field("candidate", &self.candidate.as_ref().map(|_| "<redacted>"))
            .field("code", &self.code)
            .field("message", &self.message)
            .field("fatal", &self.fatal)
            .finish()
    }
}

impl VoiceSignal {
    /// Builds a client offer.
    pub fn offer(
        voice_session_id: impl Into<String>,
        negotiation_id: impl Into<String>,
        sdp: impl Into<String>,
    ) -> Self {
        Self {
            voice_session_id: voice_session_id.into(),
            kind: "offer".to_owned(),
            negotiation_id: Some(negotiation_id.into()),
            sdp: Some(sdp.into()),
            candidate: None,
            code: None,
            message: None,
            fatal: None,
        }
    }

    /// Builds a client answer.
    pub fn answer(
        voice_session_id: impl Into<String>,
        negotiation_id: impl Into<String>,
        sdp: impl Into<String>,
    ) -> Self {
        Self {
            voice_session_id: voice_session_id.into(),
            kind: "answer".to_owned(),
            negotiation_id: Some(negotiation_id.into()),
            sdp: Some(sdp.into()),
            candidate: None,
            code: None,
            message: None,
            fatal: None,
        }
    }

    /// Builds one ICE candidate signal.
    pub fn ice(
        voice_session_id: impl Into<String>,
        negotiation_id: impl Into<String>,
        candidate: Option<VoiceCandidate>,
    ) -> Self {
        Self {
            voice_session_id: voice_session_id.into(),
            kind: "ice".to_owned(),
            negotiation_id: Some(negotiation_id.into()),
            sdp: None,
            candidate: Some(candidate),
            code: None,
            message: None,
            fatal: None,
        }
    }

    /// Validates the signal according to its type.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_voice_session_id(&self.voice_session_id) {
            return Err(ApiError::Decode(
                "VOICE_SIGNAL voice_session_id is invalid".to_owned(),
            ));
        }
        if let Some(negotiation_id) = &self.negotiation_id {
            if !is_negotiation_id(negotiation_id) {
                return Err(ApiError::Decode(
                    "VOICE_SIGNAL negotiation_id is invalid".to_owned(),
                ));
            }
        }
        match self.kind.as_str() {
            "offer" | "answer" => {
                if self.negotiation_id.is_none() {
                    return Err(ApiError::Decode(
                        "VOICE_SIGNAL offer or answer needs a negotiation_id".to_owned(),
                    ));
                }
                match self.sdp.as_deref() {
                    Some(sdp) if !sdp.is_empty() && sdp.len() <= 262_144 => {}
                    _ => {
                        return Err(ApiError::Decode("VOICE_SIGNAL SDP is invalid".to_owned()));
                    }
                }
            }
            "ice" => {
                if self.negotiation_id.is_none() {
                    return Err(ApiError::Decode(
                        "VOICE_SIGNAL ICE needs a negotiation_id".to_owned(),
                    ));
                }
                let candidate = self.candidate.as_ref().ok_or_else(|| {
                    ApiError::Decode("VOICE_SIGNAL ICE needs a candidate field".to_owned())
                })?;
                if let Some(candidate) = candidate {
                    candidate.validate()?;
                }
            }
            "error" => {
                let code = self.code.as_deref().ok_or_else(|| {
                    ApiError::Decode("VOICE_SIGNAL error needs a code".to_owned())
                })?;
                if !is_signal_error_code(code) {
                    return Err(ApiError::Decode(
                        "VOICE_SIGNAL error code is invalid".to_owned(),
                    ));
                }
                let message = self.message.as_deref().ok_or_else(|| {
                    ApiError::Decode("VOICE_SIGNAL error needs a message".to_owned())
                })?;
                if message.is_empty() || message.len() > 1024 {
                    return Err(ApiError::Decode(
                        "VOICE_SIGNAL error message is invalid".to_owned(),
                    ));
                }
                if self.fatal.is_none() {
                    return Err(ApiError::Decode(
                        "VOICE_SIGNAL error needs fatal".to_owned(),
                    ));
                }
            }
            _ => {
                return Err(ApiError::Decode(
                    "VOICE_SIGNAL type is not recognized".to_owned(),
                ));
            }
        }
        Ok(())
    }

    /// Whether this is a signal a client is allowed to send.
    pub fn is_client_signal(&self) -> bool {
        matches!(self.kind.as_str(), "offer" | "answer" | "ice")
    }
}

fn deserialize_candidate<'de, D>(
    deserializer: D,
) -> Result<Option<Option<VoiceCandidate>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<VoiceCandidate>::deserialize(deserializer).map(Some)
}

/// Whether `value` is an opaque voice session or negotiation identifier.
pub fn is_voice_session_id(value: &str) -> bool {
    is_url_safe_identifier(value, 16, 128)
}

/// Whether `value` is a valid negotiation identifier.
pub fn is_negotiation_id(value: &str) -> bool {
    is_url_safe_identifier(value, 8, 64)
}

fn is_url_safe_identifier(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-'))
}

fn is_signal_error_code(value: &str) -> bool {
    if value.is_empty() || value.len() > 64 {
        return false;
    }
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CHANNEL: &str = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const USER: &str = "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const SESSION: &str = "test-only-voice-session-0001";

    fn state() -> VoiceState {
        VoiceState {
            channel_id: Some(CHANNEL.to_owned()),
            user_id: USER.to_owned(),
            self_mute: false,
            self_deaf: false,
            server_mute: false,
            server_deaf: false,
            voice_session_id: Some(SESSION.to_owned()),
            self_video: false,
            self_stream: false,
        }
    }

    fn session() -> VoiceSession {
        VoiceSession {
            voice_session_id: SESSION.to_owned(),
            channel_id: CHANNEL.to_owned(),
            user_id: USER.to_owned(),
            self_mute: false,
            self_deaf: false,
            self_video: false,
            self_stream: false,
            server_mute: false,
            server_deaf: false,
            polite: true,
            ice_servers: vec![
                IceServer {
                    urls: vec!["stun:stun.example.test:3478".to_owned()],
                    username: None,
                    credential: None,
                },
                IceServer {
                    urls: vec!["turns:turn.example.test:5349".to_owned()],
                    username: Some("test-only-turn-user".to_owned()),
                    credential: Some("test-only-turn-credential".to_owned()),
                },
            ],
            media: VoiceMediaPolicy {
                audio_codecs: vec!["opus".to_owned()],
                video_codecs: Vec::new(),
                opus: OpusPolicy {
                    sample_rate_hz: 48_000,
                    channels: 2,
                    frame_duration_ms: 20,
                    max_bitrate_bps: 64_000,
                    dtx: true,
                    fec: true,
                },
                max_participants: 50,
            },
            participants: vec![state()],
        }
    }

    #[test]
    fn session_and_roster_validate() {
        let session = session();
        assert!(session.validate().is_ok());
        let roster = VoiceRoster {
            channel_id: CHANNEL.to_owned(),
            participants: vec![state()],
        };
        assert!(roster.validate().is_ok());
    }

    #[test]
    fn turn_servers_require_credentials() {
        let server = IceServer {
            urls: vec!["turns:turn.example.test:5349".to_owned()],
            username: None,
            credential: None,
        };
        assert!(server.validate().is_err());
        let server = IceServer {
            urls: vec!["http://turn.example.test".to_owned()],
            username: Some("u".to_owned()),
            credential: Some("c".to_owned()),
        };
        assert!(server.validate().is_err());
    }

    #[test]
    fn voice_state_rejects_mismatched_or_partial_records() {
        let mut record = state();
        record.channel_id = Some("chn_bad".to_owned());
        assert!(record.validate().is_err());

        let mut record = state();
        record.channel_id = None;
        assert!(record.validate().is_err());

        let roster = VoiceRoster {
            channel_id: CHANNEL.to_owned(),
            participants: vec![VoiceState {
                channel_id: Some("chn_01ARZ3NDEKTSV4RRFFQ69G5FAW".to_owned()),
                ..state()
            }],
        };
        assert!(roster.validate().is_err());
    }

    #[test]
    fn signals_validate_per_type_and_redact_sensitive_fields() {
        let offer = VoiceSignal::offer(SESSION, "negotiation-0001", "v=0\r\n");
        assert!(offer.validate().is_ok());
        assert!(offer.is_client_signal());

        let ice = VoiceSignal::ice(
            SESSION,
            "negotiation-0001",
            Some(VoiceCandidate {
                candidate: "candidate:1 1 UDP 2122260223 192.0.2.10 50000 typ host".to_owned(),
                sdp_mid: Some("0".to_owned()),
                sdp_mline_index: Some(0),
                username_fragment: Some("ufrag".to_owned()),
            }),
        );
        assert!(ice.validate().is_ok());

        let end = VoiceSignal::ice(SESSION, "negotiation-0001", None);
        let encoded = serde_json::to_value(&end).expect("json");
        assert!(encoded.get("candidate").is_some());
        assert!(encoded["candidate"].is_null());

        let error = VoiceSignal {
            voice_session_id: SESSION.to_owned(),
            kind: "error".to_owned(),
            negotiation_id: None,
            sdp: None,
            candidate: None,
            code: Some("rate_limited".to_owned()),
            message: Some("slow down".to_owned()),
            fatal: Some(false),
        };
        assert!(error.validate().is_ok());
        assert!(!error.is_client_signal());

        let debug = format!("{offer:?} {ice:?}");
        assert!(!debug.contains("v=0"));
        assert!(!debug.contains("192.0.2.10"));
        let debug = format!("{:?}", session().ice_servers[1]);
        assert!(!debug.contains("test-only-turn-credential"));
    }

    #[test]
    fn malformed_signals_are_rejected() {
        let mut offer = VoiceSignal::offer(SESSION, "negotiation-0001", "v=0\r\n");
        offer.sdp = None;
        assert!(offer.validate().is_err());

        let mut error = VoiceSignal {
            voice_session_id: SESSION.to_owned(),
            kind: "error".to_owned(),
            negotiation_id: None,
            sdp: None,
            candidate: None,
            code: Some("Bad Code".to_owned()),
            message: Some("x".to_owned()),
            fatal: Some(true),
        };
        assert!(error.validate().is_err());
        error.code = Some("unknown_code".to_owned());
        assert!(error.validate().is_ok());

        let unknown: VoiceSignal = serde_json::from_value(json!({
            "voice_session_id": SESSION,
            "type": "future"
        }))
        .expect("parse");
        assert!(unknown.validate().is_err());
    }

    #[test]
    fn update_requests_need_at_least_one_field() {
        assert!(VoiceUpdateRequest::default().validate().is_err());
        assert!(VoiceUpdateRequest {
            self_mute: Some(true),
            ..Default::default()
        }
        .validate()
        .is_ok());
        assert!(VoiceModerationRequest::default().validate().is_err());
        assert!(VoiceModerationRequest {
            server_deaf: Some(false),
            ..Default::default()
        }
        .validate()
        .is_ok());
    }
}
