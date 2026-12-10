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

//! Room, channel, and message wire types.

use serde::{Deserialize, Serialize};
use url::Url;

use super::{common::Timestamp, user::UserSummary};
use crate::{
    error::ApiError,
    validation::{
        is_attachment_id, is_channel_id, is_message_id, is_reaction_emoji, is_room_id, is_user_id,
    },
};

/// Cursor pagination metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageInfo {
    /// Cursor for the next page, or null at the end.
    pub next: Option<String>,
    /// Cursor for the previous page, or null at the start.
    pub prev: Option<String>,
    /// Whether another page exists in at least one direction.
    pub has_more: bool,
}

impl PageInfo {
    /// Rejects cursors outside the schema's bounds.
    pub fn validate(&self) -> Result<(), ApiError> {
        for cursor in [&self.next, &self.prev].into_iter().flatten() {
            if cursor.is_empty() || cursor.len() > 2048 {
                return Err(ApiError::Decode("page cursor is invalid".to_owned()));
            }
        }
        Ok(())
    }
}

/// A room grouping channels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    /// Room ID with the `rm_` prefix.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Display position.
    pub position: u32,
    /// Creation timestamp.
    pub created_at: Timestamp,
}

impl Room {
    /// Rejects malformed or out-of-range fields.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_room_id(&self.id) {
            return Err(ApiError::Decode("room.id is invalid".to_owned()));
        }
        if !(1..=100).contains(&self.name.chars().count()) {
            return Err(ApiError::Decode("room.name is invalid".to_owned()));
        }
        if self.position > 1000 {
            return Err(ApiError::Decode("room.position is invalid".to_owned()));
        }
        self.created_at
            .parse()
            .map_err(|_| ApiError::Decode("room.created_at is invalid".to_owned()))?;
        Ok(())
    }
}

/// A channel inside a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    /// Channel ID with the `chn_` prefix.
    pub id: String,
    /// Owning room ID.
    pub room_id: String,
    /// Open channel type: `text`, `voice`, `video`, or a future value.
    #[serde(rename = "type")]
    pub kind: String,
    /// Display name.
    pub name: String,
    /// Optional topic.
    pub topic: Option<String>,
    /// Display position within the room.
    pub position: u32,
    /// Age-restricted flag.
    pub nsfw: bool,
    /// Slowmode delay in seconds.
    pub slowmode_seconds: u32,
    /// Creation timestamp.
    pub created_at: Timestamp,
}

impl Channel {
    /// Rejects malformed or out-of-range fields.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_channel_id(&self.id) {
            return Err(ApiError::Decode("channel.id is invalid".to_owned()));
        }
        if !is_room_id(&self.room_id) {
            return Err(ApiError::Decode("channel.room_id is invalid".to_owned()));
        }
        if !is_channel_kind(&self.kind) {
            return Err(ApiError::Decode("channel.type is invalid".to_owned()));
        }
        if !(1..=100).contains(&self.name.chars().count()) {
            return Err(ApiError::Decode("channel.name is invalid".to_owned()));
        }
        if self
            .topic
            .as_ref()
            .is_some_and(|topic| topic.chars().count() > 1024)
        {
            return Err(ApiError::Decode("channel.topic is too long".to_owned()));
        }
        if self.position > 1000 || self.slowmode_seconds > 21_600 {
            return Err(ApiError::Decode(
                "channel position or slowmode is invalid".to_owned(),
            ));
        }
        self.created_at
            .parse()
            .map_err(|_| ApiError::Decode("channel.created_at is invalid".to_owned()))?;
        Ok(())
    }
}

/// Request body for `POST /api/v1/nest/rooms`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomCreateRequest {
    /// Display name.
    pub name: String,
    /// Optional display position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
}

impl RoomCreateRequest {
    /// Builds a create request with no explicit position.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            position: None,
        }
    }

    /// Rejects an empty or oversized name and an out-of-range position.
    pub fn validate(&self) -> Result<(), ApiError> {
        validate_room_name(&self.name)?;
        if self.position.is_some_and(|position| position > 1000) {
            return Err(ApiError::Decode("room.position is invalid".to_owned()));
        }
        Ok(())
    }
}

/// Request body for `PATCH /api/v1/nest/rooms/{room_id}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomUpdateRequest {
    /// Replacement display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Replacement display position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
}

impl RoomUpdateRequest {
    /// Rejects an empty request, bad names, or an out-of-range position.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.name.is_none() && self.position.is_none() {
            return Err(ApiError::Decode(
                "room update requires at least one field".to_owned(),
            ));
        }
        if let Some(name) = &self.name {
            validate_room_name(name)?;
        }
        if self.position.is_some_and(|position| position > 1000) {
            return Err(ApiError::Decode("room.position is invalid".to_owned()));
        }
        Ok(())
    }
}

/// Request body for `POST /api/v1/nest/channels`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelCreateRequest {
    /// Owning room.
    pub room_id: String,
    /// Open channel type.
    #[serde(rename = "type")]
    pub kind: String,
    /// Display name.
    pub name: String,
    /// Optional topic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Optional display position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
    /// Optional age-restricted flag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nsfw: Option<bool>,
    /// Optional slowmode delay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slowmode_seconds: Option<u32>,
}

impl ChannelCreateRequest {
    /// Builds a minimal text-channel create request.
    pub fn text(room_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            room_id: room_id.into(),
            kind: "text".to_owned(),
            name: name.into(),
            topic: None,
            position: None,
            nsfw: None,
            slowmode_seconds: None,
        }
    }

    /// Rejects malformed IDs, unknown names, and out-of-range values.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_room_id(&self.room_id) {
            return Err(ApiError::Decode("channel.room_id is invalid".to_owned()));
        }
        if !is_channel_kind(&self.kind) {
            return Err(ApiError::Decode("channel.type is invalid".to_owned()));
        }
        validate_channel_name(&self.name)?;
        validate_channel_options(self.topic.as_deref(), self.position, self.slowmode_seconds)
    }
}

/// Request body for `PATCH /api/v1/nest/channels/{channel_id}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelUpdateRequest {
    /// Replacement display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Replacement topic; `Some(None)` clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<Option<String>>,
    /// Replacement display position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
    /// Replacement age-restricted flag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nsfw: Option<bool>,
    /// Replacement slowmode delay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slowmode_seconds: Option<u32>,
}

impl ChannelUpdateRequest {
    /// Rejects an empty request and out-of-range values.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.name.is_none()
            && self.topic.is_none()
            && self.position.is_none()
            && self.nsfw.is_none()
            && self.slowmode_seconds.is_none()
        {
            return Err(ApiError::Decode(
                "channel update requires at least one field".to_owned(),
            ));
        }
        if let Some(name) = &self.name {
            validate_channel_name(name)?;
        }
        validate_channel_options(
            self.topic.as_ref().and_then(|topic| topic.as_deref()),
            self.position,
            self.slowmode_seconds,
        )
    }
}

fn validate_room_name(name: &str) -> Result<(), ApiError> {
    if !(1..=100).contains(&name.chars().count()) {
        return Err(ApiError::Decode("room.name is invalid".to_owned()));
    }
    Ok(())
}

fn validate_channel_name(name: &str) -> Result<(), ApiError> {
    if !(1..=100).contains(&name.chars().count()) {
        return Err(ApiError::Decode("channel.name is invalid".to_owned()));
    }
    Ok(())
}

fn validate_channel_options(
    topic: Option<&str>,
    position: Option<u32>,
    slowmode_seconds: Option<u32>,
) -> Result<(), ApiError> {
    if topic.is_some_and(|topic| topic.chars().count() > 1024) {
        return Err(ApiError::Decode("channel.topic is too long".to_owned()));
    }
    if position.is_some_and(|position| position > 1000) {
        return Err(ApiError::Decode("channel.position is invalid".to_owned()));
    }
    if slowmode_seconds.is_some_and(|seconds| seconds > 21_600) {
        return Err(ApiError::Decode(
            "channel.slowmode_seconds is invalid".to_owned(),
        ));
    }
    Ok(())
}

/// A message embed. v1 defines `gif`; unknown types are ignored by older
/// clients.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageEmbed {
    /// Embed type.
    #[serde(rename = "type")]
    pub kind: String,
    /// Media provider name.
    pub provider: Option<String>,
    /// Provider-specific media identifier.
    pub provider_id: Option<String>,
    /// HTTPS URL of the full media asset.
    pub url: String,
    /// HTTPS URL of a static preview image.
    pub preview_url: Option<String>,
    /// Pixel width.
    pub width: Option<u32>,
    /// Pixel height.
    pub height: Option<u32>,
    /// Accessible title or caption.
    pub title: Option<String>,
    /// Provider content rating.
    pub rating: Option<String>,
}

impl MessageEmbed {
    /// Rejects unsafe URLs and out-of-range metadata.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_embed_kind(&self.kind) {
            return Err(ApiError::Decode("embed.type is invalid".to_owned()));
        }
        for url in [Some(&self.url), self.preview_url.as_ref()]
            .into_iter()
            .flatten()
        {
            let parsed =
                Url::parse(url).map_err(|_| ApiError::Decode("embed URL is invalid".to_owned()))?;
            if parsed.scheme() != "https" {
                return Err(ApiError::Decode("embed URL must be HTTPS".to_owned()));
            }
            if url.len() > 2048 {
                return Err(ApiError::Decode("embed URL is too long".to_owned()));
            }
        }
        if self
            .provider
            .as_ref()
            .is_some_and(|value| !(1..=64).contains(&value.len()))
            || self
                .provider_id
                .as_ref()
                .is_some_and(|value| !(1..=128).contains(&value.len()))
            || self
                .title
                .as_ref()
                .is_some_and(|value| value.chars().count() > 256)
            || self
                .rating
                .as_ref()
                .is_some_and(|value| value.chars().count() > 32)
        {
            return Err(ApiError::Decode("embed metadata is invalid".to_owned()));
        }
        if self
            .width
            .is_some_and(|value| !(1..=20_000).contains(&value))
            || self
                .height
                .is_some_and(|value| !(1..=20_000).contains(&value))
        {
            return Err(ApiError::Decode("embed dimensions are invalid".to_owned()));
        }
        Ok(())
    }

    /// Validates the non-null GIF fields the nest requires on writes.
    ///
    /// Incoming messages stay lenient because older nests may have stored null
    /// title or rating values. The current nest rejects a write that omits any
    /// of these fields for `type: "gif"`.
    fn validate_gif_for_write(&self) -> Result<(), &'static str> {
        if self.kind == "gif"
            && (self
                .provider
                .as_deref()
                .is_none_or(|value| value.is_empty())
                || self
                    .provider_id
                    .as_deref()
                    .is_none_or(|value| value.is_empty())
                || self
                    .preview_url
                    .as_deref()
                    .is_none_or(|value| value.is_empty())
                || self.width.is_none()
                || self.height.is_none()
                || self.title.as_deref().is_none_or(|value| value.is_empty())
                || self.rating.as_deref().is_none_or(|value| value.is_empty()))
        {
            return Err("gif embeds require provider, provider_id, preview_url, width, height, title, and rating");
        }
        Ok(())
    }
}

/// Metadata for one uploaded attachment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// Attachment ID with the `att_` prefix.
    pub id: String,
    /// Owning message ID, or null for an unattached upload.
    pub message_id: Option<String>,
    /// Original filename.
    pub filename: String,
    /// Declared media type.
    pub content_type: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Pixel width for images.
    pub width: Option<u32>,
    /// Pixel height for images.
    pub height: Option<u32>,
    /// Download URL or absolute API path.
    pub url: String,
}

impl Attachment {
    /// Rejects malformed attachment metadata.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_attachment_id(&self.id) {
            return Err(ApiError::Decode("attachment.id is invalid".to_owned()));
        }
        if self
            .message_id
            .as_ref()
            .is_some_and(|value| !is_message_id(value))
        {
            return Err(ApiError::Decode(
                "attachment.message_id is invalid".to_owned(),
            ));
        }
        if self.filename.is_empty()
            || self.filename.chars().count() > 255
            || self.filename.contains(['/', '\\', '\0'])
        {
            return Err(ApiError::Decode(
                "attachment.filename is invalid".to_owned(),
            ));
        }
        if self.content_type.is_empty()
            || self.content_type.len() > 255
            || !self.content_type.contains('/')
        {
            return Err(ApiError::Decode(
                "attachment.content_type is invalid".to_owned(),
            ));
        }
        if self.size_bytes > 1_073_741_824 {
            return Err(ApiError::Decode(
                "attachment.size_bytes is invalid".to_owned(),
            ));
        }
        if self
            .width
            .is_some_and(|value| !(1..=100_000).contains(&value))
            || self
                .height
                .is_some_and(|value| !(1..=100_000).contains(&value))
        {
            return Err(ApiError::Decode(
                "attachment dimensions are invalid".to_owned(),
            ));
        }
        if !(self.url.starts_with("https://") || self.url.starts_with("/api/v1/"))
            || self.url.len() > 2048
        {
            return Err(ApiError::Decode("attachment.url is invalid".to_owned()));
        }
        Ok(())
    }
}

/// Aggregated reaction for one emoji.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionSummary {
    /// Emoji as sent by the client.
    pub emoji: String,
    /// Number of members who reacted.
    pub count: u32,
    /// Whether the authenticated member reacted.
    pub me: bool,
}

impl ReactionSummary {
    /// Rejects malformed reaction summaries.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !(1..=64).contains(&self.emoji.chars().count()) || self.count < 1 {
            return Err(ApiError::Decode("reaction summary is invalid".to_owned()));
        }
        Ok(())
    }
}

/// One `reaction.add` or `reaction.remove` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionEvent {
    /// Owning channel.
    pub channel_id: String,
    /// Reacted message.
    pub message_id: String,
    /// Member who changed their reaction.
    pub user_id: String,
    /// Exact emoji key.
    pub emoji: String,
    /// Reaction count after the change; zero on the last removal.
    pub count: u32,
}

impl ReactionEvent {
    /// Rejects malformed reaction events. `added` enforces the add minimum.
    pub fn validate(&self, added: bool) -> Result<(), ApiError> {
        if !is_channel_id(&self.channel_id) {
            return Err(ApiError::Decode(
                "reaction event channel_id is invalid".to_owned(),
            ));
        }
        if !is_message_id(&self.message_id) {
            return Err(ApiError::Decode(
                "reaction event message_id is invalid".to_owned(),
            ));
        }
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "reaction event user_id is invalid".to_owned(),
            ));
        }
        if !is_reaction_emoji(&self.emoji) {
            return Err(ApiError::Decode(
                "reaction event emoji is invalid".to_owned(),
            ));
        }
        if added && self.count < 1 {
            return Err(ApiError::Decode(
                "reaction.add count must be at least one".to_owned(),
            ));
        }
        Ok(())
    }
}

/// One channel message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Message ID with the `msg_` prefix.
    pub id: String,
    /// Owning channel.
    pub channel_id: String,
    /// Author snapshot.
    pub author: UserSummary,
    /// Plain text. May be empty when embeds or attachments are present.
    pub content: String,
    /// Embeds attached to the message.
    pub embeds: Vec<MessageEmbed>,
    /// Attachments.
    pub attachments: Vec<Attachment>,
    /// Aggregated reactions.
    pub reactions: Vec<ReactionSummary>,
    /// Mentioned members.
    pub mentions: Vec<UserSummary>,
    /// Parent message ID, or null.
    pub reply_to: Option<String>,
    /// Whether `@everyone` is mentioned.
    pub mention_everyone: bool,
    /// Creation timestamp.
    pub created_at: Timestamp,
    /// Last edit timestamp, or null.
    pub edited_at: Option<Timestamp>,
}

impl Message {
    /// Rejects malformed message objects before they reach the UI or cache.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_message_id(&self.id) {
            return Err(ApiError::Decode("message.id is invalid".to_owned()));
        }
        if !is_channel_id(&self.channel_id) {
            return Err(ApiError::Decode("message.channel_id is invalid".to_owned()));
        }
        self.author.validate()?;
        if self.content.chars().count() > 4000 {
            return Err(ApiError::Decode("message.content is too long".to_owned()));
        }
        if self.embeds.len() > 10 || self.attachments.len() > 10 {
            return Err(ApiError::Decode(
                "message has too many embeds or attachments".to_owned(),
            ));
        }
        for embed in &self.embeds {
            embed.validate()?;
        }
        for attachment in &self.attachments {
            attachment.validate()?;
        }
        for reaction in &self.reactions {
            reaction.validate()?;
        }
        for mention in &self.mentions {
            mention.validate()?;
        }
        if self
            .reply_to
            .as_ref()
            .is_some_and(|value| !is_message_id(value))
        {
            return Err(ApiError::Decode("message.reply_to is invalid".to_owned()));
        }
        self.created_at
            .parse()
            .map_err(|_| ApiError::Decode("message.created_at is invalid".to_owned()))?;
        if let Some(edited_at) = &self.edited_at {
            edited_at
                .parse()
                .map_err(|_| ApiError::Decode("message.edited_at is invalid".to_owned()))?;
        }
        Ok(())
    }
}

/// `GET /api/v1/channels/{id}/messages` response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageListResponse {
    /// Messages ordered oldest to newest.
    pub items: Vec<Message>,
    /// Cursor metadata.
    pub page: PageInfo,
}

impl MessageListResponse {
    /// Validates every item and the cursor envelope.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.page.validate()?;
        for message in &self.items {
            message.validate()?;
        }
        Ok(())
    }
}

/// `GET /api/v1/nest/rooms` response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomListResponse {
    /// Rooms ordered by position.
    pub items: Vec<Room>,
    /// Cursor metadata.
    pub page: PageInfo,
}

impl RoomListResponse {
    /// Validates every item and the cursor envelope.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.page.validate()?;
        for room in &self.items {
            room.validate()?;
        }
        Ok(())
    }
}

/// `GET /api/v1/nest/channels` response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelListResponse {
    /// Visible channels.
    pub items: Vec<Channel>,
    /// Cursor metadata.
    pub page: PageInfo,
}

impl ChannelListResponse {
    /// Validates every item and the cursor envelope.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.page.validate()?;
        for channel in &self.items {
            channel.validate()?;
        }
        Ok(())
    }
}

/// One message page request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageQuery {
    /// Page size, 1–100.
    pub limit: u8,
    /// Cursor for older messages.
    pub before: Option<String>,
    /// Cursor for newer messages.
    pub after: Option<String>,
    /// Cursor for a centered window.
    pub around: Option<String>,
}

impl Default for MessageQuery {
    fn default() -> Self {
        Self {
            limit: 50,
            before: None,
            after: None,
            around: None,
        }
    }
}

impl MessageQuery {
    /// Builds the newest-page query.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the page size.
    pub fn with_limit(mut self, limit: u8) -> Self {
        self.limit = limit;
        self
    }

    /// Walks toward older messages.
    pub fn before(mut self, cursor: impl Into<String>) -> Self {
        self.before = Some(cursor.into());
        self
    }

    /// Walks toward newer messages.
    pub fn after(mut self, cursor: impl Into<String>) -> Self {
        self.after = Some(cursor.into());
        self
    }

    /// Returns a window centered on a cursor.
    pub fn around(mut self, cursor: impl Into<String>) -> Self {
        self.around = Some(cursor.into());
        self
    }

    /// Rejects an empty or multi-selector query.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !(1..=100).contains(&self.limit) {
            return Err(ApiError::InvalidRequest {
                reason: "message limit must be 1–100".to_owned(),
            });
        }
        let selectors = [&self.before, &self.after, &self.around]
            .into_iter()
            .flatten()
            .count();
        if selectors > 1 {
            return Err(ApiError::InvalidRequest {
                reason: "at most one message cursor is allowed".to_owned(),
            });
        }
        for cursor in [&self.before, &self.after, &self.around]
            .into_iter()
            .flatten()
        {
            if cursor.is_empty() || cursor.len() > 2048 {
                return Err(ApiError::InvalidRequest {
                    reason: "message cursor is invalid".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// The cursor query pairs this request should send.
    pub fn cursor_params(&self) -> Vec<(&'static str, &str)> {
        if let Some(before) = &self.before {
            vec![("before", before.as_str())]
        } else if let Some(after) = &self.after {
            vec![("after", after.as_str())]
        } else if let Some(around) = &self.around {
            vec![("around", around.as_str())]
        } else {
            Vec::new()
        }
    }
}

/// `POST /api/v1/channels/{id}/messages` body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageCreateRequest {
    /// Message text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Idempotency nonce.
    pub nonce: String,
    /// Optional parent message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// Optional embeds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embeds: Vec<MessageEmbed>,
    /// Optional uploaded attachment IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachment_ids: Vec<String>,
}

impl MessageCreateRequest {
    /// Builds a text-only create request.
    pub fn text(nonce: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            content: Some(content.into()),
            nonce: nonce.into(),
            reply_to: None,
            embeds: Vec::new(),
            attachment_ids: Vec::new(),
        }
    }

    /// Adds a reply reference.
    pub fn with_reply_to(mut self, message_id: impl Into<String>) -> Self {
        self.reply_to = Some(message_id.into());
        self
    }

    /// Validates nonce, content, and optional payloads.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !(16..=128).contains(&self.nonce.len())
            || !self.nonce.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
        {
            return Err(ApiError::InvalidRequest {
                reason: "nonce must be 16–128 printable ASCII characters".to_owned(),
            });
        }
        if let Some(content) = &self.content {
            if content.chars().count() > 4000 {
                return Err(ApiError::InvalidRequest {
                    reason: "message content is too long".to_owned(),
                });
            }
        }
        if self.embeds.len() > 10 || self.attachment_ids.len() > 10 {
            return Err(ApiError::InvalidRequest {
                reason: "too many embeds or attachments".to_owned(),
            });
        }
        let has_content = self
            .content
            .as_ref()
            .is_some_and(|content| !content.trim().is_empty());
        if !has_content && self.embeds.is_empty() && self.attachment_ids.is_empty() {
            return Err(ApiError::InvalidRequest {
                reason: "message needs content, embeds, or attachments".to_owned(),
            });
        }
        if let Some(reply_to) = &self.reply_to {
            if !is_message_id(reply_to) {
                return Err(ApiError::InvalidRequest {
                    reason: "reply_to is invalid".to_owned(),
                });
            }
        }
        for embed in &self.embeds {
            embed.validate().map_err(|error| ApiError::InvalidRequest {
                reason: error.to_string(),
            })?;
            embed
                .validate_gif_for_write()
                .map_err(|reason| ApiError::InvalidRequest {
                    reason: reason.to_owned(),
                })?;
        }
        for id in &self.attachment_ids {
            if !is_attachment_id(id) {
                return Err(ApiError::InvalidRequest {
                    reason: "attachment ID is invalid".to_owned(),
                });
            }
        }
        Ok(())
    }
}

/// `PATCH /api/v1/channels/{id}/messages/{id}` body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageUpdateRequest {
    /// Replacement text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Replacement embeds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embeds: Option<Vec<MessageEmbed>>,
}

impl MessageUpdateRequest {
    /// Builds a content-only edit.
    pub fn content(content: impl Into<String>) -> Self {
        Self {
            content: Some(content.into()),
            embeds: None,
        }
    }

    /// Validates that at least one replacement field is present.
    pub fn validate(&self) -> Result<(), ApiError> {
        if self.content.is_none() && self.embeds.is_none() {
            return Err(ApiError::InvalidRequest {
                reason: "an edit needs content or embeds".to_owned(),
            });
        }
        if self
            .content
            .as_ref()
            .is_some_and(|content| content.chars().count() > 4000)
        {
            return Err(ApiError::InvalidRequest {
                reason: "message content is too long".to_owned(),
            });
        }
        if let Some(embeds) = &self.embeds {
            if embeds.len() > 10 {
                return Err(ApiError::InvalidRequest {
                    reason: "too many embeds".to_owned(),
                });
            }
            for embed in embeds {
                embed.validate().map_err(|error| ApiError::InvalidRequest {
                    reason: error.to_string(),
                })?;
                embed
                    .validate_gif_for_write()
                    .map_err(|reason| ApiError::InvalidRequest {
                        reason: reason.to_owned(),
                    })?;
            }
        }
        Ok(())
    }
}

fn is_channel_kind(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value.bytes().enumerate().all(|(index, byte)| {
            if index == 0 {
                byte.is_ascii_lowercase()
            } else {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
            }
        })
}

fn is_embed_kind(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value.bytes().enumerate().all(|(index, byte)| {
            if index == 0 {
                byte.is_ascii_lowercase()
            } else {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user() -> UserSummary {
        UserSummary {
            id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            display_name: "Ada".to_owned(),
            avatar_url: None,
            created_at: Timestamp::new("2026-12-09T12:00:00.000Z"),
        }
    }

    fn sample_message() -> Message {
        Message {
            id: "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            author: user(),
            content: "hello".to_owned(),
            embeds: Vec::new(),
            attachments: Vec::new(),
            reactions: Vec::new(),
            mentions: Vec::new(),
            reply_to: None,
            mention_everyone: false,
            created_at: Timestamp::new("2026-12-09T12:00:00.000Z"),
            edited_at: None,
        }
    }

    #[test]
    fn valid_message_parses_and_validates() {
        let value = json!({
            "id": "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "author": {
                "id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "display_name": "Ada",
                "avatar_url": null,
                "created_at": "2026-12-09T12:00:00.000Z"
            },
            "content": "hello",
            "embeds": [],
            "attachments": [],
            "reactions": [],
            "mentions": [],
            "reply_to": null,
            "mention_everyone": false,
            "created_at": "2026-12-09T12:00:00.000Z",
            "edited_at": null,
            "future": true
        });
        let message: Message = serde_json::from_value(value).expect("message");
        assert!(message.validate().is_ok());
    }

    #[test]
    fn message_rejects_bad_ids_and_dangling_reply() {
        let mut message = sample_message();
        message.id = "bad".to_owned();
        assert!(message.validate().is_err());

        let mut message = sample_message();
        message.reply_to = Some("bad".to_owned());
        assert!(message.validate().is_err());
    }

    #[test]
    fn message_validates_embeds_attachments_and_reactions() {
        let mut message = sample_message();
        message.embeds.push(MessageEmbed {
            kind: "gif".to_owned(),
            provider: Some("klipy".to_owned()),
            provider_id: Some("abc".to_owned()),
            url: "http://insecure.example/gif".to_owned(),
            preview_url: None,
            width: Some(1),
            height: Some(1),
            title: None,
            rating: None,
        });
        assert!(message.validate().is_err());

        let mut message = sample_message();
        message.attachments.push(Attachment {
            id: "att_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            message_id: None,
            filename: "../secret".to_owned(),
            content_type: "image/png".to_owned(),
            size_bytes: 1,
            width: None,
            height: None,
            url: "/api/v1/attachments/att_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
        });
        assert!(message.validate().is_err());

        let mut message = sample_message();
        message.reactions.push(ReactionSummary {
            emoji: "👍".to_owned(),
            count: 1,
            me: true,
        });
        assert!(message.validate().is_ok());
    }

    fn complete_gif_embed() -> MessageEmbed {
        MessageEmbed {
            kind: "gif".to_owned(),
            provider: Some("klipy".to_owned()),
            provider_id: Some("gif-1".to_owned()),
            url: "https://static.klipy.test/full.gif".to_owned(),
            preview_url: Some("https://static.klipy.test/preview.jpg".to_owned()),
            width: Some(320),
            height: Some(180),
            title: Some("Excited".to_owned()),
            rating: Some("unrated".to_owned()),
        }
    }

    #[test]
    fn message_create_requires_complete_gif_embeds() {
        let mut request = MessageCreateRequest::text("nonce-0123456789", "");
        request.embeds = vec![complete_gif_embed()];
        assert!(request.validate().is_ok());

        request.embeds[0].rating = None;
        assert!(request.validate().is_err());
        request.embeds[0] = complete_gif_embed();
        request.embeds[0].title = None;
        assert!(request.validate().is_err());
        request.embeds[0] = complete_gif_embed();
        request.embeds[0].preview_url = None;
        assert!(request.validate().is_err());
    }

    #[test]
    fn message_update_requires_complete_gif_embeds() {
        let mut request = MessageUpdateRequest {
            content: None,
            embeds: Some(vec![complete_gif_embed()]),
        };
        assert!(request.validate().is_ok());

        request.embeds = Some(vec![MessageEmbed {
            rating: None,
            ..complete_gif_embed()
        }]);
        assert!(request.validate().is_err());
    }

    #[test]
    fn incoming_gif_messages_remain_lenient_about_null_metadata() {
        let mut message = sample_message();
        message.embeds.push(MessageEmbed {
            title: None,
            rating: None,
            ..complete_gif_embed()
        });
        assert!(message.validate().is_ok());
    }

    #[test]
    fn message_query_allows_one_cursor_and_valid_limit() {
        assert!(MessageQuery::new().validate().is_ok());
        assert!(MessageQuery::new().with_limit(0).validate().is_err());
        assert!(MessageQuery::new().with_limit(101).validate().is_err());
        assert!(MessageQuery::new()
            .before("a")
            .after("b")
            .validate()
            .is_err());
        assert_eq!(
            MessageQuery::new().before("cursor").cursor_params(),
            vec![("before", "cursor")]
        );
    }

    #[test]
    fn create_request_requires_printable_nonce_and_payload() {
        assert!(MessageCreateRequest::text("nonce-0123456789", "hello")
            .validate()
            .is_ok());
        assert!(MessageCreateRequest::text("short", "hello")
            .validate()
            .is_err());
        assert!(MessageCreateRequest::text("nonce-0123456789", "   ")
            .validate()
            .is_err());
        let request = MessageCreateRequest::text("nonce-0123456789", "hello")
            .with_reply_to("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV");
        assert!(request.validate().is_ok());
        let serialized = serde_json::to_value(&request).expect("json");
        assert_eq!(serialized["nonce"], "nonce-0123456789");
        assert_eq!(serialized["content"], "hello");
        assert_eq!(serialized["reply_to"], "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV");
    }

    #[test]
    fn reaction_events_validate_counts_and_ids() {
        let event: ReactionEvent = serde_json::from_value(serde_json::json!({
            "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "message_id": "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "user_id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "emoji": "👍",
            "count": 1
        }))
        .expect("event");
        event.validate(true).expect("add");
        event.validate(false).expect("remove");

        let mut zero = event.clone();
        zero.count = 0;
        assert!(zero.validate(true).is_err());
        assert!(zero.validate(false).is_ok());

        let mut bad = event;
        bad.emoji = String::new();
        assert!(bad.validate(false).is_err());
    }

    #[test]
    fn update_request_requires_a_field() {
        assert!(MessageUpdateRequest {
            content: None,
            embeds: None
        }
        .validate()
        .is_err());
        assert!(MessageUpdateRequest::content("edited").validate().is_ok());
    }

    #[test]
    fn room_and_channel_lists_validate_items() {
        let room = Room {
            id: "rm_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            name: "General".to_owned(),
            position: 0,
            created_at: Timestamp::new("2026-12-09T12:00:00.000Z"),
        };
        assert!(room.validate().is_ok());
        let channel = Channel {
            id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            room_id: room.id.clone(),
            kind: "text".to_owned(),
            name: "general".to_owned(),
            topic: None,
            position: 0,
            nsfw: false,
            slowmode_seconds: 0,
            created_at: Timestamp::new("2026-12-09T12:00:00.000Z"),
        };
        assert!(channel.validate().is_ok());
        let list = ChannelListResponse {
            items: vec![channel],
            page: PageInfo {
                next: None,
                prev: None,
                has_more: false,
            },
        };
        assert!(list.validate().is_ok());
    }
}
