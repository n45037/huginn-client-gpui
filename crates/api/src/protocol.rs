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

//! Protocol types shared by the REST and gateway clients.
//!
//! The pinned `huginn-protocol` spec vendored under `spec/` is normative. Every
//! type mirrors a schema in the pinned snapshot rather than being invented
//! here. Unknown object members are ignored, as v1 requires.

pub mod auth;
pub mod chat;
pub mod common;
pub mod flock;
pub mod gateway;
pub mod member;
pub mod user;
pub mod voice;
pub mod well_known;

pub use auth::{ChallengeResponse, RegistrationProfile, TokenPair};
pub use chat::{
    Attachment, Channel, ChannelCreateRequest, ChannelListResponse, ChannelUpdateRequest, Message,
    MessageCreateRequest, MessageEmbed, MessageListResponse, MessageQuery, MessageUpdateRequest,
    PageInfo, ReactionEvent, ReactionSummary, Room, RoomCreateRequest, RoomListResponse,
    RoomUpdateRequest,
};
pub use common::Timestamp;
pub use flock::{
    FlockLimits, FlockListingStatus, FlockNest, FlockNestListResponse, FlockQuery, FlockSort,
    FlockSummary, FlockWellKnown,
};
pub use gateway::{
    DispatchPayload, GatewayClientMessage, GatewayMessage, GatewayToken, HeartbeatPayload,
    HelloPayload, IdentifyPayload, ReadyPayload,
};
pub use member::{
    Member, MemberListResponse, MemberRemoveEvent, PresenceUpdateEvent, Role, RoleDeleteEvent,
    RoleListResponse, TypingStartEvent,
};
pub use user::UserSummary;
pub use voice::{
    IceServer, OpusPolicy, VoiceCandidate, VoiceJoinRequest, VoiceMediaPolicy,
    VoiceModerationRequest, VoiceRoster, VoiceSession, VoiceSignal, VoiceSpeakingEvent, VoiceState,
    VoiceUpdateRequest, MEDIA_CAPABILITY,
};
pub use well_known::{
    ApiInfo, ApiVersion, Features, GatewayInfo, GatewayVersion, NestLimits, NestSummary,
    SoftwareInfo, WellKnown,
};

/// Returns the `SPEC_VERSION` of the vendored protocol snapshot.
///
/// The file is embedded at compile time so a stale runtime file cannot change
/// the version the client was built against.
pub fn spec_version() -> &'static str {
    include_str!("../../../spec/SPEC_VERSION").trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_version_is_embedded_and_non_empty() {
        let version = spec_version();
        assert!(!version.is_empty(), "SPEC_VERSION must not be empty");
        assert!(
            !version.contains('\n'),
            "SPEC_VERSION must be a single line"
        );
    }

    #[test]
    fn spec_version_has_a_major_minor_patch_shape() {
        let version = spec_version();
        let core = version.split(['-', '+']).next().unwrap_or_default();
        let parts: Vec<_> = core.split('.').collect();
        assert_eq!(parts.len(), 3, "expected semver, got {version}");
        assert!(parts.iter().all(|part| !part.is_empty()));
    }
}
