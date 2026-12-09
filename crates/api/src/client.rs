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

//! REST client for nest discovery and authentication.
//!
//! The client validates every untrusted value that participates in signing,
//! URL selection, or credential handling. It never follows redirects, never
//! disables TLS verification, and never includes response bodies or tokens in
//! errors.

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use reqwest::{
    header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
    Method, Response, StatusCode,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::{
    error::ApiError,
    protocol::{
        auth::{
            ChallengeRequest, ChallengeResponse, LogoutRequest, RefreshRequest, RegisterRequest,
            RegistrationProfile, TokenPair, VerifyRequest,
        },
        chat::{
            Attachment, Channel, ChannelCreateRequest, ChannelListResponse, ChannelUpdateRequest,
            Message, MessageCreateRequest, MessageListResponse, MessageQuery, MessageUpdateRequest,
            Room, RoomCreateRequest, RoomListResponse, RoomUpdateRequest,
        },
        member::{MemberListResponse, RoleListResponse},
        voice::{
            VoiceJoinRequest, VoiceModerationRequest, VoiceRoster, VoiceSession, VoiceState,
            VoiceUpdateRequest,
        },
        well_known::WellKnown,
    },
    validation::{
        is_challenge, is_channel_id, is_error_code, is_message_id, is_request_id, is_room_id,
        is_secure_or_loopback, is_secure_websocket_or_loopback,
    },
    version::{negotiate, NegotiatedVersions},
};
use huginn_identity::{PublicKey, Signature};

const USER_AGENT: &str = concat!("huginn-client/", env!("CARGO_PKG_VERSION"));
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_RETRY_AFTER_SECONDS: u64 = 7 * 24 * 60 * 60;

/// Bytes returned by an authenticated attachment download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadedAttachment {
    /// File bytes.
    pub bytes: Vec<u8>,
    /// Response media type, when supplied.
    pub content_type: Option<String>,
}

/// A validated discovery result for one nest.
#[derive(Clone, Debug)]
pub struct DiscoveredNest {
    /// The parsed well-known document.
    pub well_known: WellKnown,
    /// The negotiated REST and gateway versions.
    pub versions: NegotiatedVersions,
    /// The validated REST base URL.
    pub api_base: Url,
    /// The validated gateway URL.
    pub gateway_url: Url,
}

/// A REST client bound to one nest.
pub struct NestClient {
    http: reqwest::Client,
    origin: Url,
    api_base: Arc<RwLock<Url>>,
}

impl NestClient {
    /// Builds a client for a user-supplied nest URL.
    pub fn new(nest_url: &str) -> Result<Self, ApiError> {
        let origin = parse_nest_url(nest_url)?;
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| ApiError::Client(error.to_string()))?;
        let default_api_base = parse_api_base_url(origin.as_str())?
            .join("api/v1/")
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "cannot build the default API base URL".to_owned(),
            })?;
        Ok(Self {
            http,
            api_base: Arc::new(RwLock::new(default_api_base)),
            origin,
        })
    }

    /// The URL the user entered, normalized to an origin.
    pub fn base_url(&self) -> &Url {
        &self.origin
    }

    /// The current REST base URL after discovery.
    pub fn api_base(&self) -> Result<Url, ApiError> {
        self.api_base
            .read()
            .map(|base| base.clone())
            .map_err(|_| ApiError::Client("internal state lock is poisoned".to_owned()))
    }

    /// Fetches and validates `/.well-known/huginn`.
    pub async fn fetch_well_known(&self) -> Result<WellKnown, ApiError> {
        let mut origin = self.origin.clone();
        origin.set_path("/");
        origin.set_query(None);
        origin.set_fragment(None);
        let url = origin
            .join("/.well-known/huginn")
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "cannot build the well-known URL".to_owned(),
            })?;

        let response = self
            .http
            .get(url)
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(ApiError::Transport)?;
        let document: WellKnown = self.decode(response).await?;
        document.validate()?;
        Ok(document)
    }

    /// Fetches discovery metadata and negotiates versions.
    pub async fn discover(&self) -> Result<DiscoveredNest, ApiError> {
        let well_known = self.fetch_well_known().await?;
        let versions = negotiate(&well_known)?;
        let api_base = parse_api_base_url(&well_known.api.base_url)
            .map_err(|error| decode_url_error("api.base_url", error))?;
        let gateway_url = parse_gateway_url(&well_known.gateway.url)
            .map_err(|error| decode_url_error("gateway.url", error))?;
        let public_url = Url::parse(&well_known.nest.public_url)
            .map_err(|_| ApiError::Decode("well-known nest.public_url is not a URL".to_owned()))?;

        // The user-entered origin is the trust anchor. A document served by one
        // origin must not redirect credential-bearing auth or gateway traffic to
        // a different origin, or it could relay one identity to another nest.
        ensure_same_origin("nest.public_url", &public_url, &self.origin)?;
        ensure_same_origin("api.base_url", &api_base, &self.origin)?;
        ensure_same_origin("gateway.url", &gateway_url, &self.origin)?;

        let mut current = self
            .api_base
            .write()
            .map_err(|_| ApiError::Client("internal state lock is poisoned".to_owned()))?;
        *current = api_base.clone();

        Ok(DiscoveredNest {
            well_known,
            versions,
            api_base,
            gateway_url,
        })
    }

    /// Requests a single-use challenge for a public key.
    pub async fn request_challenge(
        &self,
        public_key: &PublicKey,
    ) -> Result<ChallengeResponse, ApiError> {
        let encoded = public_key.to_base64url();
        let response: ChallengeResponse = self
            .post_json(
                self.endpoint("auth/challenge")?,
                &ChallengeRequest {
                    public_key: &encoded,
                },
            )
            .await?;
        response.validate()?;
        Ok(response)
    }

    /// Verifies a challenge signature and returns a rotating token pair.
    pub async fn verify(
        &self,
        public_key: &PublicKey,
        challenge: &ChallengeResponse,
        signature: &Signature,
    ) -> Result<TokenPair, ApiError> {
        let public_key = public_key.to_base64url();
        let signature = signature.to_base64url();
        let tokens: TokenPair = self
            .post_json(
                self.endpoint("auth/verify")?,
                &VerifyRequest {
                    public_key: &public_key,
                    challenge: &challenge.challenge,
                    signature: &signature,
                },
            )
            .await?;
        tokens.validate()?;
        Ok(tokens)
    }

    /// Registers a new account and returns a rotating token pair.
    pub async fn register(
        &self,
        public_key: &PublicKey,
        challenge: &ChallengeResponse,
        signature: &Signature,
        profile: &RegistrationProfile,
    ) -> Result<TokenPair, ApiError> {
        let profile = profile.clone().normalized();
        profile.validate()?;
        let public_key = public_key.to_base64url();
        let signature = signature.to_base64url();
        let tokens: TokenPair = self
            .post_json(
                self.endpoint("auth/register")?,
                &RegisterRequest {
                    public_key: &public_key,
                    challenge: &challenge.challenge,
                    signature: &signature,
                    username: &profile.username,
                    display_name: profile.display_name.as_deref(),
                    invite_code: profile.invite_code.as_deref(),
                },
            )
            .await?;
        tokens.validate()?;
        Ok(tokens)
    }

    /// Rotates a refresh token.
    pub async fn refresh(&self, refresh_token: &str) -> Result<TokenPair, ApiError> {
        if !(16..=4096).contains(&refresh_token.len()) {
            return Err(ApiError::InvalidRequest {
                reason: "refresh token has an invalid length".to_owned(),
            });
        }
        let tokens: TokenPair = self
            .post_json(
                self.endpoint("auth/refresh")?,
                &RefreshRequest { refresh_token },
            )
            .await?;
        tokens.validate()?;
        Ok(tokens)
    }

    /// Lists every visible room, following cursors.
    pub async fn list_rooms(
        &self,
        access_token: &str,
    ) -> Result<Vec<crate::protocol::Room>, ApiError> {
        let authorization = bearer(access_token)?;
        let mut rooms = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let mut url = self.endpoint("nest/rooms")?;
            {
                let mut query = url.query_pairs_mut();
                query.append_pair("limit", "100");
                if let Some(cursor) = &cursor {
                    query.append_pair("cursor", cursor);
                }
            }
            let page: RoomListResponse = self.get_json_authed(url, &authorization).await?;
            page.validate()?;
            rooms.extend(page.items);
            match page.page.next {
                Some(next) if page.page.has_more && Some(&next) != cursor.as_ref() => {
                    cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok(rooms)
    }

    /// Lists every channel visible to the authenticated member, following
    /// cursors.
    pub async fn list_channels(
        &self,
        access_token: &str,
    ) -> Result<Vec<crate::protocol::Channel>, ApiError> {
        let authorization = bearer(access_token)?;
        let mut channels = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let mut url = self.endpoint("nest/channels")?;
            {
                let mut query = url.query_pairs_mut();
                query.append_pair("limit", "100");
                if let Some(cursor) = &cursor {
                    query.append_pair("cursor", cursor);
                }
            }
            let page: ChannelListResponse = self.get_json_authed(url, &authorization).await?;
            page.validate()?;
            channels.extend(page.items);
            match page.page.next {
                Some(next) if page.page.has_more && Some(&next) != cursor.as_ref() => {
                    cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok(channels)
    }

    /// Creates a room. Requires `MANAGE_CHANNELS` on the nest.
    pub async fn create_room(
        &self,
        access_token: &str,
        request: RoomCreateRequest,
    ) -> Result<crate::protocol::Room, ApiError> {
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint("nest/rooms")?;
        let room: Room = self.post_json_authed(url, &authorization, &request).await?;
        room.validate()?;
        Ok(room)
    }

    /// Updates a room. Requires `MANAGE_CHANNELS` on the nest.
    pub async fn update_room(
        &self,
        access_token: &str,
        room_id: &str,
        request: RoomUpdateRequest,
    ) -> Result<crate::protocol::Room, ApiError> {
        if !is_room_id(room_id) {
            return Err(ApiError::Decode("room_id is invalid".to_owned()));
        }
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("nest/rooms/{room_id}"))?;
        let room: Room = self
            .patch_json_authed(url, &authorization, &request)
            .await?;
        room.validate()?;
        Ok(room)
    }

    /// Deletes a room. Requires `MANAGE_CHANNELS` and no remaining channels.
    pub async fn delete_room(&self, access_token: &str, room_id: &str) -> Result<(), ApiError> {
        if !is_room_id(room_id) {
            return Err(ApiError::Decode("room_id is invalid".to_owned()));
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("nest/rooms/{room_id}"))?;
        self.delete_authed(url, &authorization).await
    }

    /// Creates a channel. Requires `MANAGE_CHANNELS` on the nest.
    pub async fn create_channel(
        &self,
        access_token: &str,
        request: ChannelCreateRequest,
    ) -> Result<crate::protocol::Channel, ApiError> {
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint("nest/channels")?;
        let channel: Channel = self.post_json_authed(url, &authorization, &request).await?;
        channel.validate()?;
        Ok(channel)
    }

    /// Updates a channel. Requires `MANAGE_CHANNELS` on the nest.
    pub async fn update_channel(
        &self,
        access_token: &str,
        channel_id: &str,
        request: ChannelUpdateRequest,
    ) -> Result<crate::protocol::Channel, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::Decode("channel_id is invalid".to_owned()));
        }
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("nest/channels/{channel_id}"))?;
        let channel: Channel = self
            .patch_json_authed(url, &authorization, &request)
            .await?;
        channel.validate()?;
        Ok(channel)
    }

    /// Deletes a channel. Requires `MANAGE_CHANNELS` on the nest.
    pub async fn delete_channel(
        &self,
        access_token: &str,
        channel_id: &str,
    ) -> Result<(), ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::Decode("channel_id is invalid".to_owned()));
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("nest/channels/{channel_id}"))?;
        self.delete_authed(url, &authorization).await
    }

    /// Publishes a typing indicator. The endpoint returns no body.
    pub async fn send_typing(&self, access_token: &str, channel_id: &str) -> Result<(), ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::Decode("channel_id is invalid".to_owned()));
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/typing"))?;
        self.method_authed(Method::POST, url, &authorization).await
    }

    /// Lists every nest member, following cursors.
    pub async fn list_members(
        &self,
        access_token: &str,
    ) -> Result<Vec<crate::protocol::Member>, ApiError> {
        let authorization = bearer(access_token)?;
        let mut members = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let mut url = self.endpoint("nest/members")?;
            {
                let mut query = url.query_pairs_mut();
                query.append_pair("limit", "100");
                if let Some(cursor) = &cursor {
                    query.append_pair("cursor", cursor);
                }
            }
            let page: MemberListResponse = self.get_json_authed(url, &authorization).await?;
            page.validate()?;
            members.extend(page.items);
            match page.page.next {
                Some(next) if page.page.has_more && Some(&next) != cursor.as_ref() => {
                    cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok(members)
    }

    /// Lists every nest role, following cursors.
    pub async fn list_roles(
        &self,
        access_token: &str,
    ) -> Result<Vec<crate::protocol::Role>, ApiError> {
        let authorization = bearer(access_token)?;
        let mut roles = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let mut url = self.endpoint("nest/roles")?;
            {
                let mut query = url.query_pairs_mut();
                query.append_pair("limit", "100");
                if let Some(cursor) = &cursor {
                    query.append_pair("cursor", cursor);
                }
            }
            let page: RoleListResponse = self.get_json_authed(url, &authorization).await?;
            page.validate()?;
            roles.extend(page.items);
            match page.page.next {
                Some(next) if page.page.has_more && Some(&next) != cursor.as_ref() => {
                    cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok(roles)
    }

    /// Lists one page of channel messages.
    pub async fn list_messages(
        &self,
        access_token: &str,
        channel_id: &str,
        query: &MessageQuery,
    ) -> Result<MessageListResponse, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        query.validate()?;
        let authorization = bearer(access_token)?;
        let mut url = self.endpoint(&format!("channels/{channel_id}/messages"))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("limit", &query.limit.to_string());
            for (name, value) in query.cursor_params() {
                pairs.append_pair(name, value);
            }
        }
        let page: MessageListResponse = self.get_json_authed(url, &authorization).await?;
        page.validate()?;
        Ok(page)
    }

    /// Creates a message with an idempotency nonce.
    pub async fn send_message(
        &self,
        access_token: &str,
        channel_id: &str,
        request: &MessageCreateRequest,
    ) -> Result<Message, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/messages"))?;
        let message: Message = self.post_json_authed(url, &authorization, request).await?;
        message.validate()?;
        Ok(message)
    }

    /// Edits a message's content or embeds.
    pub async fn edit_message(
        &self,
        access_token: &str,
        channel_id: &str,
        message_id: &str,
        request: &MessageUpdateRequest,
    ) -> Result<Message, ApiError> {
        if !is_channel_id(channel_id) || !is_message_id(message_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel or message ID is invalid".to_owned(),
            });
        }
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/messages/{message_id}"))?;
        let message: Message = self.patch_json_authed(url, &authorization, request).await?;
        message.validate()?;
        Ok(message)
    }

    /// Deletes a message. The operation is idempotent.
    pub async fn delete_message(
        &self,
        access_token: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<(), ApiError> {
        if !is_channel_id(channel_id) || !is_message_id(message_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel or message ID is invalid".to_owned(),
            });
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/messages/{message_id}"))?;
        self.delete_authed(url, &authorization).await
    }

    /// Fetches the authoritative voice roster for one channel.
    pub async fn voice_roster(
        &self,
        access_token: &str,
        channel_id: &str,
    ) -> Result<VoiceRoster, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/voice"))?;
        let roster: VoiceRoster = self.get_json_authed(url, &authorization).await?;
        roster.validate()?;
        Ok(roster)
    }

    /// Joins a voice channel. A move replaces the old session server-side.
    pub async fn join_voice(
        &self,
        access_token: &str,
        channel_id: &str,
        request: &VoiceJoinRequest,
    ) -> Result<VoiceSession, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/voice"))?;
        let session: VoiceSession = self.post_json_authed(url, &authorization, request).await?;
        session.validate()?;
        Ok(session)
    }

    /// Updates the caller's own voice flags.
    pub async fn update_voice(
        &self,
        access_token: &str,
        channel_id: &str,
        request: &VoiceUpdateRequest,
    ) -> Result<VoiceSession, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/voice"))?;
        let session: VoiceSession = self.patch_json_authed(url, &authorization, request).await?;
        session.validate()?;
        Ok(session)
    }

    /// Leaves a voice channel. The operation is idempotent.
    pub async fn leave_voice(&self, access_token: &str, channel_id: &str) -> Result<(), ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/voice"))?;
        self.delete_authed(url, &authorization).await
    }

    /// Server-mutes or server-deafens another member.
    pub async fn moderate_voice(
        &self,
        access_token: &str,
        channel_id: &str,
        user_id: &str,
        request: &VoiceModerationRequest,
    ) -> Result<VoiceState, ApiError> {
        if !is_channel_id(channel_id) || !crate::validation::is_user_id(user_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel or user ID is invalid".to_owned(),
            });
        }
        request.validate()?;
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/voice/{user_id}"))?;
        let state: VoiceState = self.patch_json_authed(url, &authorization, request).await?;
        state.validate()?;
        Ok(state)
    }

    /// Uploads one file for a message. The caller enforces the nest's
    /// advertised size limit before reading the file.
    pub async fn upload_attachment(
        &self,
        access_token: &str,
        channel_id: &str,
        filename: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<Attachment, ApiError> {
        if !is_channel_id(channel_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel ID is invalid".to_owned(),
            });
        }
        let filename = filename.trim();
        if filename.is_empty()
            || filename.chars().count() > 255
            || filename.contains(['/', '\\', '\0'])
        {
            return Err(ApiError::InvalidRequest {
                reason: "attachment filename is invalid".to_owned(),
            });
        }
        if content_type.is_empty()
            || content_type.len() > 255
            || !content_type.contains('/')
            || content_type.chars().any(char::is_control)
        {
            return Err(ApiError::InvalidRequest {
                reason: "attachment content type is invalid".to_owned(),
            });
        }
        if bytes.len() > 1_073_741_824 {
            return Err(ApiError::InvalidRequest {
                reason: "attachment exceeds the protocol size limit".to_owned(),
            });
        }
        let authorization = bearer(access_token)?;
        let url = self.endpoint(&format!("channels/{channel_id}/attachments"))?;
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(filename.to_owned())
            .mime_str(content_type)
            .map_err(|_| ApiError::InvalidRequest {
                reason: "attachment content type cannot be encoded".to_owned(),
            })?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let response = self
            .http
            .post(url)
            .header(AUTHORIZATION, authorization)
            .multipart(form)
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        let attachment: Attachment = self.decode(response).await?;
        attachment.validate()?;
        Ok(attachment)
    }

    /// Downloads an attachment with bearer auth. Only the connected nest's
    /// origin receives the token; absolute foreign URLs are rejected.
    pub async fn download_attachment(
        &self,
        access_token: &str,
        url: &str,
        max_bytes: usize,
    ) -> Result<DownloadedAttachment, ApiError> {
        if max_bytes == 0 {
            return Err(ApiError::InvalidRequest {
                reason: "download limit must be positive".to_owned(),
            });
        }
        let authorization = bearer(access_token)?;
        let url = parse_attachment_download_url(url, &self.origin)?;
        let response = self
            .http
            .get(url)
            .header(AUTHORIZATION, authorization)
            .send()
            .await
            .map_err(ApiError::Transport)?;
        if !response.status().is_success() {
            let (meta, body) = read_response(response).await?;
            check_success(&meta, &body)?;
            return Err(ApiError::Decode("attachment download failed".to_owned()));
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.split(';').next().unwrap_or(value).trim().to_owned())
            .filter(|value| !value.is_empty() && value.len() <= 255);
        let mut body = Vec::new();
        let mut response = response;
        while let Some(chunk) = response.chunk().await.map_err(ApiError::Transport)? {
            if body.len() + chunk.len() > max_bytes {
                return Err(ApiError::ResponseTooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(DownloadedAttachment {
            bytes: body,
            content_type,
        })
    }

    /// Adds the authenticated member's reaction. Idempotent.
    pub async fn add_reaction(
        &self,
        access_token: &str,
        channel_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> Result<(), ApiError> {
        let authorization = bearer(access_token)?;
        let url = self.reaction_url(channel_id, message_id, emoji)?;
        self.method_authed(Method::PUT, url, &authorization).await
    }

    /// Removes the authenticated member's reaction. Idempotent.
    pub async fn remove_reaction(
        &self,
        access_token: &str,
        channel_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> Result<(), ApiError> {
        let authorization = bearer(access_token)?;
        let url = self.reaction_url(channel_id, message_id, emoji)?;
        self.method_authed(Method::DELETE, url, &authorization)
            .await
    }

    fn reaction_url(
        &self,
        channel_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> Result<Url, ApiError> {
        if !is_channel_id(channel_id) || !is_message_id(message_id) {
            return Err(ApiError::InvalidRequest {
                reason: "channel or message ID is invalid".to_owned(),
            });
        }
        if !crate::validation::is_reaction_emoji(emoji) {
            return Err(ApiError::InvalidRequest {
                reason: "reaction emoji is invalid".to_owned(),
            });
        }
        let mut url = self.endpoint(&format!(
            "channels/{channel_id}/messages/{message_id}/reactions"
        ))?;
        url.path_segments_mut()
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "API base URL cannot be joined with a reaction".to_owned(),
            })?
            .push(emoji)
            .push("@me");
        Ok(url)
    }

    /// Revokes a refresh token. Callers must clear local tokens regardless of
    /// the result.
    pub async fn logout(&self, refresh_token: &str) -> Result<(), ApiError> {
        if !(16..=4096).contains(&refresh_token.len()) {
            return Err(ApiError::InvalidRequest {
                reason: "refresh token has an invalid length".to_owned(),
            });
        }
        let response = self
            .http
            .post(self.endpoint("auth/logout")?)
            .json(&LogoutRequest { refresh_token })
            .send()
            .await
            .map_err(ApiError::Transport)?;
        self.expect_success(response).await
    }

    fn endpoint(&self, relative: &str) -> Result<Url, ApiError> {
        self.api_base()?
            .join(relative)
            .map_err(|_| ApiError::InvalidBaseUrl {
                reason: "API base URL cannot be joined with an endpoint".to_owned(),
            })
    }

    async fn post_json<B, R>(&self, url: Url, body: &B) -> Result<R, ApiError>
    where
        B: Serialize + ?Sized,
        R: DeserializeOwned,
    {
        let response = self
            .http
            .post(url)
            .header(ACCEPT, "application/json")
            .json(body)
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.decode(response).await
    }

    async fn get_json_authed<R>(&self, url: Url, authorization: &HeaderValue) -> Result<R, ApiError>
    where
        R: DeserializeOwned,
    {
        let response = self
            .http
            .get(url)
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, authorization.clone())
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.decode(response).await
    }

    async fn post_json_authed<B, R>(
        &self,
        url: Url,
        authorization: &HeaderValue,
        body: &B,
    ) -> Result<R, ApiError>
    where
        B: Serialize + ?Sized,
        R: DeserializeOwned,
    {
        let response = self
            .http
            .post(url)
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, authorization.clone())
            .json(body)
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.decode(response).await
    }

    async fn patch_json_authed<B, R>(
        &self,
        url: Url,
        authorization: &HeaderValue,
        body: &B,
    ) -> Result<R, ApiError>
    where
        B: Serialize + ?Sized,
        R: DeserializeOwned,
    {
        let response = self
            .http
            .patch(url)
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, authorization.clone())
            .json(body)
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.decode(response).await
    }

    async fn delete_authed(&self, url: Url, authorization: &HeaderValue) -> Result<(), ApiError> {
        let response = self
            .http
            .delete(url)
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, authorization.clone())
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.expect_success(response).await
    }

    async fn method_authed(
        &self,
        method: Method,
        url: Url,
        authorization: &HeaderValue,
    ) -> Result<(), ApiError> {
        let response = self
            .http
            .request(method, url)
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, authorization.clone())
            .send()
            .await
            .map_err(ApiError::Transport)?;
        tracing::debug!(status = response.status().as_u16(), "nest REST response");
        self.expect_success(response).await
    }

    async fn decode<R: DeserializeOwned>(&self, response: Response) -> Result<R, ApiError> {
        let (meta, body) = read_response(response).await?;
        check_success(&meta, &body)?;
        serde_json::from_slice(&body).map_err(|error| ApiError::Decode(error.to_string()))
    }

    async fn expect_success(&self, response: Response) -> Result<(), ApiError> {
        let (meta, body) = read_response(response).await?;
        check_success(&meta, &body)
    }
}

pub(crate) struct ResponseMeta {
    status: StatusCode,
    request_id: Option<String>,
    retry_after: Option<u64>,
}

pub(crate) async fn read_response(
    mut response: Response,
) -> Result<(ResponseMeta, Vec<u8>), ApiError> {
    let status = response.status();
    let request_id = header_request_id(response.headers());
    let retry_after = header_retry_after(response.headers());

    if let Some(length) = response.content_length() {
        if length > MAX_RESPONSE_BYTES as u64 {
            return Err(ApiError::ResponseTooLarge);
        }
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(ApiError::Transport)? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(ApiError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }

    Ok((
        ResponseMeta {
            status,
            request_id,
            retry_after,
        },
        body,
    ))
}

pub(crate) fn check_success(meta: &ResponseMeta, body: &[u8]) -> Result<(), ApiError> {
    if meta.status.is_redirection() {
        return Err(ApiError::Redirect);
    }
    if meta.status.is_success() {
        return Ok(());
    }

    let (code, request_id, retry_after) =
        parse_error_envelope(body, meta.request_id.clone(), meta.retry_after);
    tracing::debug!(
        status = meta.status.as_u16(),
        code = code.as_deref().unwrap_or("-"),
        request_id = request_id.as_deref().unwrap_or("-"),
        "nest REST error"
    );
    Err(ApiError::Status {
        status: meta.status.as_u16(),
        code,
        request_id,
        retry_after,
    })
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    #[serde(default)]
    details: Option<Value>,
    #[serde(default)]
    request_id: Option<String>,
}

fn parse_error_envelope(
    body: &[u8],
    header_request_id: Option<String>,
    header_retry_after: Option<u64>,
) -> (Option<String>, Option<String>, Option<u64>) {
    let Ok(envelope) = serde_json::from_slice::<ErrorEnvelope>(body) else {
        return (None, header_request_id, header_retry_after);
    };

    let code = is_error_code(&envelope.error.code).then_some(envelope.error.code);
    let request_id = envelope
        .error
        .request_id
        .filter(|value| is_request_id(value))
        .or(header_request_id);
    let retry_after = header_retry_after.or_else(|| {
        envelope
            .error
            .details
            .as_ref()
            .and_then(|details| details.get("retry_after"))
            .and_then(Value::as_u64)
            .map(|seconds| seconds.min(MAX_RETRY_AFTER_SECONDS))
    });

    (code, request_id, retry_after)
}

fn header_request_id(headers: &HeaderMap) -> Option<String> {
    let value = headers.get("x-request-id")?.to_str().ok()?.trim();
    is_request_id(value).then(|| value.to_owned())
}

fn header_retry_after(headers: &HeaderMap) -> Option<u64> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    value
        .parse::<u64>()
        .ok()
        .map(|seconds| seconds.min(MAX_RETRY_AFTER_SECONDS))
}

fn bearer(token: &str) -> Result<HeaderValue, ApiError> {
    if !(16..=4096).contains(&token.len()) {
        return Err(ApiError::InvalidRequest {
            reason: "access token has an invalid length".to_owned(),
        });
    }
    HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| ApiError::InvalidRequest {
        reason: "access token cannot be encoded".to_owned(),
    })
}

/// Normalizes a user-entered nest URL to an HTTPS origin.
///
/// Plain HTTP is accepted only for loopback development addresses. A path,
/// query, fragment, or embedded credentials are rejected.
pub fn parse_nest_url(input: &str) -> Result<Url, ApiError> {
    let mut url = parse_http_url(input)?;
    if url.path() != "/" && !url.path().is_empty() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "use the nest root URL without a path".to_owned(),
        });
    }
    url.set_path("/");
    Ok(url)
}

/// Resolves an attachment URL against the connected nest and rejects foreign
/// origins, so a bearer token can never be sent to another host.
pub fn parse_attachment_download_url(input: &str, origin: &Url) -> Result<Url, ApiError> {
    let input = input.trim();
    if input.is_empty() || input.len() > 2048 {
        return Err(ApiError::InvalidRequest {
            reason: "attachment URL is invalid".to_owned(),
        });
    }
    let mut url = if input.starts_with("/api/v1/") {
        origin.join(input).map_err(|_| ApiError::InvalidBaseUrl {
            reason: "attachment URL cannot be resolved".to_owned(),
        })?
    } else {
        Url::parse(input).map_err(|_| ApiError::InvalidBaseUrl {
            reason: "attachment URL is not a URL".to_owned(),
        })?
    };
    if !is_secure_or_loopback(&url) {
        return Err(ApiError::InvalidBaseUrl {
            reason: "attachment URL must use HTTPS".to_owned(),
        });
    }
    if normalized_origin(&url) != normalized_origin(origin) {
        return Err(ApiError::InvalidBaseUrl {
            reason: "attachment URL must use the connected nest origin".to_owned(),
        });
    }
    url.set_fragment(None);
    Ok(url)
}

/// Validates a REST base URL and keeps a trailing slash for relative joins.
pub fn parse_api_base_url(input: &str) -> Result<Url, ApiError> {
    let mut url = parse_http_url(input)?;
    let path = url.path().trim_end_matches('/');
    url.set_path(&format!("{path}/"));
    Ok(url)
}

/// Validates a gateway URL.
pub fn parse_gateway_url(input: &str) -> Result<Url, ApiError> {
    let url = Url::parse(input.trim()).map_err(|_| ApiError::InvalidBaseUrl {
        reason: "gateway URL is not a valid URL".to_owned(),
    })?;
    if url.host().is_none() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL has no host".to_owned(),
        });
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL must not contain credentials".to_owned(),
        });
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL must not contain a query or fragment".to_owned(),
        });
    }
    if !is_secure_websocket_or_loopback(&url) {
        return Err(ApiError::InvalidBaseUrl {
            reason: "gateway URL must use wss or loopback ws".to_owned(),
        });
    }
    Ok(url)
}

pub(crate) fn parse_http_url(input: &str) -> Result<Url, ApiError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL is empty".to_owned(),
        });
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let url = Url::parse(&candidate).map_err(|_| ApiError::InvalidBaseUrl {
        reason: "URL is malformed".to_owned(),
    })?;

    if url.host().is_none() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL has no host".to_owned(),
        });
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must not contain credentials".to_owned(),
        });
    }
    if url.query().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must not contain a query".to_owned(),
        });
    }
    if url.fragment().is_some() {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must not contain a fragment".to_owned(),
        });
    }
    if !is_secure_or_loopback(&url) {
        return Err(ApiError::InvalidBaseUrl {
            reason: "URL must use https (http is allowed only on loopback)".to_owned(),
        });
    }
    Ok(url)
}

fn ensure_same_origin(label: &str, url: &Url, origin: &Url) -> Result<(), ApiError> {
    if normalized_origin(url) == normalized_origin(origin) {
        Ok(())
    } else {
        Err(ApiError::Decode(format!(
            "well-known {label} must use the connected nest origin"
        )))
    }
}

fn normalized_origin(url: &Url) -> (&str, Option<&str>, Option<u16>) {
    // WebSocket schemes share the host and port of their HTTP counterpart.
    let scheme = match url.scheme() {
        "ws" => "http",
        "wss" => "https",
        other => other,
    };
    (scheme, url.host_str(), url.port_or_known_default())
}

fn decode_url_error(field: &str, error: ApiError) -> ApiError {
    match error {
        ApiError::InvalidBaseUrl { reason } => {
            ApiError::Decode(format!("well-known {field} is invalid: {reason}"))
        }
        other => other,
    }
}

/// Validates a raw challenge value. Exposed for tests and callers that cache a
/// challenge across an async boundary.
pub fn validate_challenge_value(value: &str) -> bool {
    is_challenge(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::auth::TokenPair;
    use huginn_identity::Identity;
    use serde_json::json;
    use wiremock::{
        matchers::{header, method, path, path_regex, query_param, query_param_is_missing},
        Mock, MockServer, ResponseTemplate,
    };

    const NEST_ID: &str = "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const USER_ID: &str = "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const CHALLENGE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn well_known_json(base: &str, api_versions: &[&str]) -> Value {
        let gateway_base = base.replacen("http", "ws", 1);
        json!({
            "spec_version": "1.0.0-rc.1",
            "nest": {
                "id": NEST_ID,
                "name": "Test Nest",
                "description": null,
                "icon_url": null,
                "public_url": base
            },
            "api": {
                "versions": api_versions,
                "base_url": format!("{base}/api/v1")
            },
            "gateway": {
                "versions": ["1"],
                "url": format!("{gateway_base}/gateway")
            },
            "features": {"text": true},
            "future_field": "ignored"
        })
    }

    fn token_json() -> Value {
        json!({
            "token_type": "Bearer",
            "access_token": "a".repeat(32),
            "access_expires_at": "2026-12-08T12:15:00.000Z",
            "refresh_token": "r".repeat(32),
            "refresh_expires_at": "2027-01-07T12:00:00.000Z",
            "user": {
                "id": USER_ID,
                "display_name": "Ada",
                "avatar_url": null,
                "created_at": "2026-12-08T12:00:00.000Z"
            }
        })
    }

    async fn mock_well_known(server: &MockServer, api_versions: &[&str]) {
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .and(header("accept", "application/json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(well_known_json(&server.uri(), api_versions)),
            )
            .mount(server)
            .await;
    }

    async fn mock_challenge(server: &MockServer) {
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/challenge"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "nest_id": NEST_ID,
                "challenge": CHALLENGE,
                "expires_at": "2099-01-01T00:00:00.000Z"
            })))
            .mount(server)
            .await;
    }

    async fn mock_tokens(server: &MockServer, route: &str, status: u16) {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(status).set_body_json(token_json()))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn discovery_selects_versions_and_api_base() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        let client = NestClient::new(&server.uri()).expect("client");
        let discovered = client.discover().await.expect("discover");
        assert_eq!(discovered.versions.api, 1);
        assert_eq!(discovered.versions.gateway, 1);
        assert_eq!(discovered.well_known.nest.id, NEST_ID);
        assert_eq!(discovered.api_base.path(), "/api/v1/");
    }

    #[tokio::test]
    async fn incompatible_versions_fail_without_an_auth_attempt() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v9"]).await;
        let client = NestClient::new(&server.uri()).expect("client");
        let error = client.discover().await.expect_err("incompatible");
        assert!(matches!(error, ApiError::Incompatible { .. }));
    }

    #[tokio::test]
    async fn cross_origin_api_base_is_rejected() {
        let server = MockServer::start().await;
        let mut document = well_known_json(&server.uri(), &["v1"]);
        document["api"]["base_url"] = json!("https://other.example.test/api/v1");
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .respond_with(ResponseTemplate::new(200).set_body_json(document))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let error = client.discover().await.expect_err("cross-origin API");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[tokio::test]
    async fn cross_origin_public_url_is_rejected() {
        let server = MockServer::start().await;
        let mut document = well_known_json(&server.uri(), &["v1"]);
        document["nest"]["public_url"] = json!("https://other.example.test");
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .respond_with(ResponseTemplate::new(200).set_body_json(document))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let error = client
            .discover()
            .await
            .expect_err("cross-origin public URL");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[tokio::test]
    async fn challenge_and_verify_use_the_canonical_signature() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_challenge(&server).await;
        mock_tokens(&server, "/api/v1/auth/verify", 200).await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let challenge = client
            .request_challenge(&identity.public_key())
            .await
            .expect("challenge");
        let signature = identity.sign_auth_challenge(&challenge.nest_id, &challenge.challenge);
        let tokens = client
            .verify(&identity.public_key(), &challenge, &signature)
            .await
            .expect("verify");
        assert_eq!(tokens.user.id, USER_ID);

        let requests = server.received_requests().await.expect("requests");
        let verify = requests
            .iter()
            .find(|request| request.url.path() == "/api/v1/auth/verify")
            .expect("verify request");
        let body: Value = serde_json::from_slice(&verify.body).expect("json body");
        assert_eq!(body["public_key"], identity.public_key().to_base64url());
        assert_eq!(body["challenge"], CHALLENGE);
        assert_eq!(body["signature"], signature.to_base64url());
    }

    #[tokio::test]
    async fn auth_session_registers_after_not_registered() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_challenge(&server).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/verify"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "error": {
                    "code": "not_registered",
                    "message": "unknown key",
                    "details": null,
                    "request_id": "req-1"
                }
            })))
            .mount(&server)
            .await;
        mock_tokens(&server, "/api/v1/auth/register", 201).await;

        let client = NestClient::new(&server.uri()).expect("client");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let profile = RegistrationProfile::new("ada").with_display_name("Ada");
        let session = crate::session::AuthSession::authenticate(&client, &identity, Some(&profile))
            .await
            .expect("register");
        assert_eq!(session.tokens.user.id, USER_ID);
    }

    #[tokio::test]
    async fn auth_session_requires_a_profile_for_a_new_key() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_challenge(&server).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/verify"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "error": {
                    "code": "not_registered",
                    "message": "unknown key",
                    "details": null,
                    "request_id": "req-1"
                }
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let error = crate::session::AuthSession::authenticate(&client, &identity, None)
            .await
            .expect_err("registration required");
        assert!(matches!(error, ApiError::RegistrationRequired { .. }));
    }

    #[tokio::test]
    async fn error_envelope_and_retry_after_are_preserved() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/challenge"))
            .respond_with(
                ResponseTemplate::new(429)
                    .insert_header("Retry-After", "7")
                    .set_body_json(json!({
                        "error": {
                            "code": "rate_limited",
                            "message": "slow down",
                            "details": {"retry_after": 3},
                            "request_id": "req-42"
                        }
                    })),
            )
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let (identity, _phrase) = Identity::generate().expect("identity");
        let error = client
            .request_challenge(&identity.public_key())
            .await
            .expect_err("rate limited");
        assert_eq!(error.status_code(), Some(429));
        assert_eq!(error.code(), Some("rate_limited"));
        assert_eq!(error.request_id(), Some("req-42"));
        assert_eq!(error.retry_after(), Some(7));
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/.well-known/huginn"))
            .respond_with(ResponseTemplate::new(302).insert_header("Location", "/elsewhere"))
            .mount(&server)
            .await;
        let client = NestClient::new(&server.uri()).expect("client");
        let error = client.fetch_well_known().await.expect_err("redirect");
        assert!(matches!(error, ApiError::Redirect));
    }

    #[tokio::test]
    async fn refresh_rotates_tokens() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        mock_tokens(&server, "/api/v1/auth/refresh", 200).await;
        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let tokens = client.refresh(&"r".repeat(32)).await.expect("refresh");
        assert_eq!(tokens.user.id, USER_ID);
    }

    fn page_json(next: Option<&str>, has_more: bool) -> Value {
        json!({"next": next, "prev": null, "has_more": has_more})
    }

    fn room_json(id: &str, position: u32) -> Value {
        json!({
            "id": id,
            "name": format!("Room {position}"),
            "position": position,
            "created_at": "2026-12-09T12:00:00.000Z"
        })
    }

    fn channel_json(id: &str, room_id: &str, position: u32) -> Value {
        json!({
            "id": id,
            "room_id": room_id,
            "type": "text",
            "name": format!("channel-{position}"),
            "topic": null,
            "position": position,
            "nsfw": false,
            "slowmode_seconds": 0,
            "created_at": "2026-12-09T12:00:00.000Z"
        })
    }

    fn message_json(id: &str, content: &str) -> Value {
        json!({
            "id": id,
            "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "author": user_json(),
            "content": content,
            "embeds": [],
            "attachments": [],
            "reactions": [],
            "mentions": [],
            "reply_to": null,
            "mention_everyone": false,
            "created_at": "2026-12-09T12:00:00.000Z",
            "edited_at": null
        })
    }

    fn user_json() -> Value {
        json!({
            "id": USER_ID,
            "display_name": "Ada",
            "avatar_url": null,
            "created_at": "2026-12-09T12:00:00.000Z"
        })
    }

    fn member_json(nickname: Option<&str>) -> Value {
        json!({
            "user": user_json(),
            "nickname": nickname,
            "joined_at": "2026-12-09T12:00:00.000Z",
            "roles": ["role_01ARZ3NDEKTSV4RRFFQ69G5FAV"],
            "timeout_until": null,
            "is_owner": false
        })
    }

    fn role_json(id: &str, position: u32) -> Value {
        json!({
            "id": id,
            "name": format!("Role {position}"),
            "color": "#3BA55D",
            "permissions": "1106",
            "position": position,
            "hoist": true,
            "mentionable": true,
            "is_default": false,
            "created_at": "2026-12-09T12:00:00.000Z"
        })
    }

    fn attachment_json() -> Value {
        json!({
            "id": "att_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "message_id": null,
            "filename": "photo.png",
            "content_type": "image/png",
            "size_bytes": 3,
            "width": 1,
            "height": 1,
            "url": "/api/v1/attachments/att_01ARZ3NDEKTSV4RRFFQ69G5FAV"
        })
    }

    fn chat_token() -> String {
        "a".repeat(32)
    }

    #[tokio::test]
    async fn room_and_channel_lists_follow_cursor_pages() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/rooms"))
            .and(query_param_is_missing("cursor"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [room_json("rm_01ARZ3NDEKTSV4RRFFQ69G5FAV", 0)],
                "page": page_json(Some("room-cursor"), true)
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/rooms"))
            .and(query_param("cursor", "room-cursor"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [room_json("rm_01ARZ3NDEKTSV4RRFFQ69G5FAW", 1)],
                "page": page_json(None, false)
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/channels"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [channel_json(
                    "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    "rm_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    0
                )],
                "page": page_json(None, false)
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let token = chat_token();
        let rooms = client.list_rooms(&token).await.expect("rooms");
        assert_eq!(rooms.len(), 2);
        assert_eq!(rooms[1].position, 1);
        let channels = client.list_channels(&token).await.expect("channels");
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].kind, "text");

        let requests = server.received_requests().await.expect("requests");
        let channels_request = requests
            .iter()
            .find(|request| request.url.path() == "/api/v1/nest/channels")
            .expect("channel request");
        assert_eq!(
            channels_request.headers["authorization"],
            format!("Bearer {token}")
        );
    }

    #[tokio::test]
    async fn room_channel_crud_and_typing_use_authenticated_routes() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        let room_id = "rm_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        let channel_id = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        Mock::given(method("POST"))
            .and(path("/api/v1/nest/rooms"))
            .respond_with(ResponseTemplate::new(201).set_body_json(room_json(room_id, 0)))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(format!("/api/v1/nest/rooms/{room_id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": room_id,
                "name": "Renamed",
                "position": 0,
                "created_at": "2026-12-09T12:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(format!("/api/v1/nest/rooms/{room_id}")))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/v1/nest/channels"))
            .respond_with(
                ResponseTemplate::new(201).set_body_json(channel_json(channel_id, room_id, 0)),
            )
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(format!("/api/v1/nest/channels/{channel_id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": channel_id,
                "room_id": room_id,
                "type": "text",
                "name": "renamed",
                "topic": null,
                "position": 0,
                "nsfw": false,
                "slowmode_seconds": 0,
                "created_at": "2026-12-09T12:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(format!("/api/v1/nest/channels/{channel_id}")))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!("/api/v1/channels/{channel_id}/typing")))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let token = chat_token();
        let room = client
            .create_room(&token, RoomCreateRequest::new("General"))
            .await
            .expect("create room");
        assert_eq!(room.id, room_id);
        let updated = client
            .update_room(
                &token,
                room_id,
                RoomUpdateRequest {
                    name: Some("Renamed".to_owned()),
                    position: None,
                },
            )
            .await
            .expect("update room");
        assert_eq!(updated.name, "Renamed");
        client
            .delete_room(&token, room_id)
            .await
            .expect("delete room");
        let channel = client
            .create_channel(&token, ChannelCreateRequest::text(room_id, "general"))
            .await
            .expect("create channel");
        assert_eq!(channel.id, channel_id);
        let updated = client
            .update_channel(
                &token,
                channel_id,
                ChannelUpdateRequest {
                    name: Some("renamed".to_owned()),
                    ..Default::default()
                },
            )
            .await
            .expect("update channel");
        assert_eq!(updated.name, "renamed");
        client
            .delete_channel(&token, channel_id)
            .await
            .expect("delete channel");
        client
            .send_typing(&token, channel_id)
            .await
            .expect("typing");

        let requests = server.received_requests().await.expect("requests");
        for path in [
            "/api/v1/nest/rooms",
            "/api/v1/nest/channels",
            "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/typing",
        ] {
            assert!(
                requests.iter().any(|request| request.url.path() == path),
                "missing {path}"
            );
        }
        assert!(requests.iter().all(|request| {
            request.url.path().starts_with("/.well-known/")
                || request.headers["authorization"] == format!("Bearer {token}")
        }));
    }

    #[tokio::test]
    async fn member_and_role_lists_follow_cursor_pages() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/members"))
            .and(query_param_is_missing("cursor"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [member_json(Some("Ada"))],
                "page": page_json(Some("member-cursor"), true)
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/members"))
            .and(query_param("cursor", "member-cursor"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [member_json(None)],
                "page": page_json(None, false)
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/roles"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [
                    role_json("role_01ARZ3NDEKTSV4RRFFQ69G5FAV", 10),
                    role_json("role_01ARZ3NDEKTSV4RRFFQ69G5FAW", 0)
                ],
                "page": page_json(None, false)
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let token = chat_token();
        let members = client.list_members(&token).await.expect("members");
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].display_label(), "Ada");
        assert_eq!(members[1].display_label(), "Ada");
        let roles = client.list_roles(&token).await.expect("roles");
        assert_eq!(roles.len(), 2);
        assert_eq!(roles[0].position, 10);

        let requests = server.received_requests().await.expect("requests");
        let member_request = requests
            .iter()
            .find(|request| request.url.path() == "/api/v1/nest/members")
            .expect("member request");
        assert_eq!(
            member_request.headers["authorization"],
            format!("Bearer {token}")
        );
    }

    #[tokio::test]
    async fn malformed_roles_are_rejected_before_caching() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("GET"))
            .and(path("/api/v1/nest/roles"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [{
                    "id": "role_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    "name": "Broken",
                    "color": "green",
                    "permissions": "0",
                    "position": 0,
                    "hoist": false,
                    "mentionable": false,
                    "is_default": false,
                    "created_at": "2026-12-09T12:00:00.000Z"
                }],
                "page": page_json(None, false)
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let error = client
            .list_roles(&chat_token())
            .await
            .expect_err("invalid role");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[tokio::test]
    async fn attachment_upload_uses_multipart_and_bearer_auth() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/attachments",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(attachment_json()))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let token = chat_token();
        let attachment = client
            .upload_attachment(
                &token,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "photo.png",
                "image/png",
                vec![1, 2, 3],
            )
            .await
            .expect("upload");
        assert_eq!(attachment.id, "att_01ARZ3NDEKTSV4RRFFQ69G5FAV");
        assert_eq!(attachment.message_id, None);

        let requests = server.received_requests().await.expect("requests");
        let request = requests.first().expect("upload request");
        assert_eq!(request.headers["authorization"], format!("Bearer {token}"));
        let content_type = request.headers["content-type"].to_str().expect("type");
        assert!(content_type.starts_with("multipart/form-data; boundary="));
        assert!(String::from_utf8_lossy(&request.body).contains("photo.png"));
    }

    #[tokio::test]
    async fn attachment_download_stays_on_the_nest_origin_and_enforces_the_limit() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/attachments/att_01ARZ3NDEKTSV4RRFFQ69G5FAV"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "image/png")
                    .set_body_bytes(vec![1, 2, 3]),
            )
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let token = chat_token();
        let downloaded = client
            .download_attachment(
                &token,
                "/api/v1/attachments/att_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                64,
            )
            .await
            .expect("download");
        assert_eq!(downloaded.bytes, vec![1, 2, 3]);
        assert_eq!(downloaded.content_type.as_deref(), Some("image/png"));

        let error = client
            .download_attachment(
                &token,
                "/api/v1/attachments/att_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                2,
            )
            .await
            .expect_err("limit");
        assert!(matches!(error, ApiError::ResponseTooLarge));

        let error = client
            .download_attachment(&token, "https://evil.example.test/file.png", 64)
            .await
            .expect_err("foreign origin");
        assert!(matches!(error, ApiError::InvalidBaseUrl { .. }));
    }

    #[tokio::test]
    async fn reactions_use_put_and_delete_with_encoded_emoji_paths() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path_regex(
                r"^/api/v1/channels/chn_[0-9A-Z]+/messages/msg_[0-9A-Z]+/reactions/.+/@me$",
            ))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path_regex(
                r"^/api/v1/channels/chn_[0-9A-Z]+/messages/msg_[0-9A-Z]+/reactions/.+/@me$",
            ))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let token = chat_token();
        client
            .add_reaction(
                &token,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "👍",
            )
            .await
            .expect("add");
        client
            .remove_reaction(
                &token,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "👍",
            )
            .await
            .expect("remove");

        let requests = server.received_requests().await.expect("requests");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].method.as_str(), "PUT");
        assert_eq!(requests[1].method.as_str(), "DELETE");
        assert!(requests[0].url.path().contains("%F0%9F%91%8D"));
        assert_eq!(
            requests[0].headers["authorization"],
            format!("Bearer {token}")
        );
    }

    #[tokio::test]
    async fn message_list_uses_one_cursor_and_bearer_auth() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("GET"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages",
            ))
            .and(query_param("limit", "3"))
            .and(query_param("before", "older-cursor"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [
                    message_json("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV", "one"),
                    message_json("msg_01ARZ3NDEKTSV4RRFFQ69G5FAW", "two")
                ],
                "page": page_json(Some("older-2"), true)
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let token = chat_token();
        let page = client
            .list_messages(
                &token,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                &MessageQuery::new().with_limit(3).before("older-cursor"),
            )
            .await
            .expect("messages");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[1].content, "two");
        assert_eq!(page.page.next.as_deref(), Some("older-2"));

        let requests = server.received_requests().await.expect("requests");
        let request = requests
            .iter()
            .find(|request| request.url.path().ends_with("/messages"))
            .expect("message request");
        assert_eq!(request.headers["authorization"], format!("Bearer {token}"));
        let query: std::collections::HashMap<_, _> =
            request.url.query_pairs().into_owned().collect();
        assert_eq!(query.get("limit").map(String::as_str), Some("3"));
        assert_eq!(
            query.get("before").map(String::as_str),
            Some("older-cursor")
        );
        assert!(!query.contains_key("after"));
        assert!(!query.contains_key("around"));
    }

    #[tokio::test]
    async fn message_query_rejects_two_selectors_before_network() {
        let client = NestClient::new("http://127.0.0.1:9").expect("client");
        let error = client
            .list_messages(
                &chat_token(),
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                &MessageQuery::new().before("a").after("b"),
            )
            .await
            .expect_err("query");
        assert!(matches!(error, ApiError::InvalidRequest { .. }));
    }

    #[tokio::test]
    async fn send_edit_and_delete_use_authenticated_message_routes() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("POST"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages",
            ))
            .respond_with(
                ResponseTemplate::new(201)
                    .set_body_json(message_json("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV", "sent")),
            )
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages/msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            ))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(message_json("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV", "edited")),
            )
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages/msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            ))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let token = chat_token();
        let channel = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        let message = client
            .send_message(
                &token,
                channel,
                &MessageCreateRequest::text("nonce-0123456789", "sent"),
            )
            .await
            .expect("send");
        assert_eq!(message.content, "sent");
        let edited = client
            .edit_message(
                &token,
                channel,
                &message.id,
                &MessageUpdateRequest::content("edited"),
            )
            .await
            .expect("edit");
        assert_eq!(edited.content, "edited");
        client
            .delete_message(&token, channel, &message.id)
            .await
            .expect("delete");

        let requests = server.received_requests().await.expect("requests");
        let send = requests
            .iter()
            .find(|request| request.method.as_str() == "POST")
            .expect("send request");
        let body: Value = serde_json::from_slice(&send.body).expect("body");
        assert_eq!(body["nonce"], "nonce-0123456789");
        assert_eq!(body["content"], "sent");
        assert_eq!(send.headers["authorization"], format!("Bearer {token}"));
    }

    #[tokio::test]
    async fn edit_conflicts_are_typed_errors() {
        let server = MockServer::start().await;
        Mock::given(method("PATCH"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages/msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            ))
            .respond_with(ResponseTemplate::new(409).set_body_json(json!({
                "error": {
                    "code": "conflict",
                    "message": "message changed",
                    "details": null,
                    "request_id": "req-2"
                }
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let error = client
            .edit_message(
                &chat_token(),
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                &MessageUpdateRequest::content("edited"),
            )
            .await
            .expect_err("edit conflict");
        assert_eq!(error.code(), Some("conflict"));
        assert_eq!(error.status_code(), Some(409));
    }

    #[tokio::test]
    async fn nonce_conflict_and_malformed_messages_are_typed_errors() {
        let server = MockServer::start().await;
        mock_well_known(&server, &["v1"]).await;
        Mock::given(method("POST"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages",
            ))
            .respond_with(ResponseTemplate::new(409).set_body_json(json!({
                "error": {
                    "code": "nonce_conflict",
                    "message": "nonce reused",
                    "details": {"message_id": "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV"},
                    "request_id": "req-1"
                }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/messages",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [{
                    "id": "bad",
                    "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    "author": {
                        "id": USER_ID,
                        "display_name": "Ada",
                        "avatar_url": null,
                        "created_at": "2026-12-09T12:00:00.000Z"
                    },
                    "content": "bad",
                    "embeds": [], "attachments": [], "reactions": [], "mentions": [],
                    "reply_to": null, "mention_everyone": false,
                    "created_at": "2026-12-09T12:00:00.000Z", "edited_at": null
                }],
                "page": page_json(None, false)
            })))
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        client.discover().await.expect("discover");
        let token = chat_token();
        let error = client
            .send_message(
                &token,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                &MessageCreateRequest::text("nonce-0123456789", "hello"),
            )
            .await
            .expect_err("nonce conflict");
        assert_eq!(error.code(), Some("nonce_conflict"));

        let error = client
            .list_messages(
                &token,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                &MessageQuery::new(),
            )
            .await
            .expect_err("bad message");
        assert!(matches!(error, ApiError::Decode(_)));
    }

    #[test]
    fn nest_urls_are_normalized_and_validated() {
        assert_eq!(
            parse_nest_url("nest.example.test")
                .expect("normalize")
                .as_str(),
            "https://nest.example.test/"
        );
        assert!(parse_nest_url("http://127.0.0.1:8080").is_ok());
        assert!(parse_nest_url("http://nest.example.test").is_err());
        assert!(parse_nest_url("https://nest.example.test/some/path").is_err());
        assert!(parse_nest_url("https://user:pass@nest.example.test").is_err());
        assert!(parse_nest_url("https://nest.example.test?x=1").is_err());
        assert!(parse_nest_url("ftp://nest.example.test").is_err());
    }

    #[test]
    fn api_base_urls_keep_a_trailing_slash() {
        let url = parse_api_base_url("https://nest.example.test/api/v1").expect("api base");
        assert_eq!(url.as_str(), "https://nest.example.test/api/v1/");
    }

    #[test]
    fn gateway_urls_must_be_secure() {
        assert!(parse_gateway_url("wss://nest.example.test/gateway").is_ok());
        assert!(parse_gateway_url("ws://127.0.0.1:8080/gateway").is_ok());
        assert!(parse_gateway_url("ws://nest.example.test/gateway").is_err());
        assert!(parse_gateway_url("https://nest.example.test").is_err());
    }

    #[tokio::test]
    async fn token_pair_fields_round_trip_from_the_wire() {
        let tokens: TokenPair = serde_json::from_value(token_json()).expect("tokens");
        assert!(tokens.validate().is_ok());
        assert_eq!(tokens.user.display_name, "Ada");
    }

    fn voice_state_json(channel: &str, user: &str) -> Value {
        json!({
            "channel_id": channel,
            "user_id": user,
            "self_mute": false,
            "self_deaf": false,
            "server_mute": false,
            "server_deaf": false,
            "voice_session_id": "test-only-voice-session-0001",
            "self_video": false,
            "self_stream": false
        })
    }

    fn voice_session_json() -> Value {
        json!({
            "voice_session_id": "test-only-voice-session-0001",
            "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "user_id": USER_ID,
            "self_mute": false,
            "self_deaf": false,
            "self_video": false,
            "self_stream": false,
            "server_mute": false,
            "server_deaf": false,
            "polite": true,
            "ice_servers": [{
                "urls": ["stun:stun.example.test:3478"]
            }, {
                "urls": ["turns:turn.example.test:5349"],
                "username": "test-only-turn-user",
                "credential": "test-only-turn-credential"
            }],
            "media": {
                "audio_codecs": ["opus"],
                "video_codecs": [],
                "opus": {
                    "sample_rate_hz": 48000,
                    "channels": 2,
                    "frame_duration_ms": 20,
                    "max_bitrate_bps": 64000,
                    "dtx": true,
                    "fec": true
                },
                "max_participants": 50
            },
            "participants": [voice_state_json(
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                USER_ID
            )]
        })
    }

    #[tokio::test]
    async fn voice_routes_use_bearer_and_validate_responses() {
        let server = MockServer::start().await;
        let channel = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        let base = "/api/v1/channels/chn_01ARZ3NDEKTSV4RRFFQ69G5FAV/voice";
        Mock::given(method("GET"))
            .and(path(base))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "channel_id": channel,
                "participants": [voice_state_json(channel, USER_ID)]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(base))
            .respond_with(ResponseTemplate::new(201).set_body_json(voice_session_json()))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(base))
            .respond_with(ResponseTemplate::new(200).set_body_json(voice_session_json()))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(base))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(format!("{base}/{USER_ID}")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(voice_state_json(channel, USER_ID)),
            )
            .mount(&server)
            .await;

        let client = NestClient::new(&server.uri()).expect("client");
        let token = chat_token();
        let roster = client.voice_roster(&token, channel).await.expect("roster");
        assert_eq!(roster.participants.len(), 1);

        let session = client
            .join_voice(
                &token,
                channel,
                &VoiceJoinRequest {
                    self_mute: true,
                    ..VoiceJoinRequest::new()
                },
            )
            .await
            .expect("join");
        assert!(session.polite);
        assert_eq!(session.ice_servers.len(), 2);

        client
            .update_voice(
                &token,
                channel,
                &VoiceUpdateRequest {
                    self_deaf: Some(true),
                    ..Default::default()
                },
            )
            .await
            .expect("update");
        client.leave_voice(&token, channel).await.expect("leave");
        let state = client
            .moderate_voice(
                &token,
                channel,
                USER_ID,
                &VoiceModerationRequest {
                    server_mute: Some(true),
                    ..Default::default()
                },
            )
            .await
            .expect("moderate");
        assert_eq!(state.user_id, USER_ID);

        let requests = server.received_requests().await.expect("requests");
        assert_eq!(requests.len(), 5);
        assert!(requests
            .iter()
            .all(|request| request.headers["authorization"] == format!("Bearer {token}")));
        let join = requests
            .iter()
            .find(|request| request.method.as_str() == "POST")
            .expect("join request");
        let body: Value = serde_json::from_slice(&join.body).expect("join json");
        assert_eq!(body["self_mute"], true);
    }

    #[tokio::test]
    async fn voice_requests_reject_invalid_ids_before_network() {
        let server = MockServer::start().await;
        let client = NestClient::new(&server.uri()).expect("client");
        let token = chat_token();
        assert!(matches!(
            client.voice_roster(&token, "chn_bad").await,
            Err(ApiError::InvalidRequest { .. })
        ));
        assert!(matches!(
            client
                .update_voice(
                    &token,
                    "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    &VoiceUpdateRequest::default()
                )
                .await,
            Err(ApiError::InvalidRequest { .. })
        ));
        assert!(matches!(
            client
                .moderate_voice(
                    &token,
                    "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    "usr_bad",
                    &VoiceModerationRequest {
                        server_mute: Some(true),
                        ..Default::default()
                    }
                )
                .await,
            Err(ApiError::InvalidRequest { .. })
        ));
        assert!(server
            .received_requests()
            .await
            .expect("requests")
            .is_empty());
    }
}
