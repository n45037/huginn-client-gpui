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

//! REST client, protocol types, and typed errors for a Huginn nest.

pub mod client;
pub mod error;
pub mod flock;
pub mod protocol;
pub mod session;
pub mod validation;
pub mod version;

pub use client::{
    parse_api_base_url, parse_gateway_url, parse_nest_url, DiscoveredNest, NestClient,
};
pub use error::ApiError;
pub use flock::{parse_flock_url, DiscoveredFlock, FlockClient};
pub use protocol::{
    spec_version, Attachment, Channel, ChannelCreateRequest, ChannelListResponse,
    ChannelUpdateRequest, DispatchPayload, FlockLimits, FlockListingStatus, FlockNest,
    FlockNestListResponse, FlockQuery, FlockSort, FlockSummary, FlockWellKnown,
    GatewayClientMessage, GatewayMessage, GatewayToken, HeartbeatPayload, HelloPayload, IceServer,
    IdentifyPayload, Member, MemberListResponse, MemberRemoveEvent, Message, MessageCreateRequest,
    MessageEmbed, MessageListResponse, MessageQuery, MessageUpdateRequest, OpusPolicy, PageInfo,
    PresenceUpdateEvent, ReactionEvent, ReactionSummary, ReadyPayload, RegistrationProfile, Role,
    RoleDeleteEvent, RoleListResponse, Room, RoomCreateRequest, RoomListResponse,
    RoomUpdateRequest, Timestamp, TypingStartEvent, UserSummary, VoiceCandidate, VoiceJoinRequest,
    VoiceMediaPolicy, VoiceModerationRequest, VoiceRoster, VoiceSession, VoiceSignal,
    VoiceSpeakingEvent, VoiceState, VoiceUpdateRequest, MEDIA_CAPABILITY,
};
pub use session::AuthSession;
pub use version::{
    negotiate, NegotiatedVersions, SUPPORTED_API_VERSIONS, SUPPORTED_GATEWAY_VERSIONS,
};
