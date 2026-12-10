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

//! Pure chat timeline state.
//!
//! The view renders [`ChatState`] and emits intents. Network, SQLite, and
//! gateway work stays in the app crate. Timestamps are RFC 3339 strings from the
//! wire; grouping and clock formatting are presentation rules.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use time::{format_description::well_known::Rfc3339, OffsetDateTime};

/// Grouping continues while consecutive messages share an author and fit in a
/// five-minute window.
pub const GROUP_WINDOW_SECONDS: i64 = 5 * 60;

/// Delivery state of one timeline row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatMessageState {
    /// Confirmed by the nest.
    Sent,
    /// An optimistic send still in the outbox.
    Pending,
    /// A send that failed and is waiting for retry.
    Failed,
    /// A send the nest rejected permanently; it will not be retried.
    Rejected {
        /// Safe explanation shown under the message.
        message: String,
    },
}

/// One attachment rendered with a message or pending upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatAttachment {
    /// Attachment ID with the `att_` prefix, or empty while uploading.
    pub id: String,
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
    /// Authenticated download URL or API path.
    pub url: String,
    /// Local owner-only preview file, when downloaded.
    pub preview_path: Option<String>,
}

impl ChatAttachment {
    /// Whether this attachment should be previewed as an image.
    pub fn is_image(&self) -> bool {
        self.content_type.starts_with("image/")
    }

    /// Human-readable size.
    pub fn size_label(&self) -> String {
        format_bytes(self.size_bytes)
    }
}

/// One aggregated reaction on a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReaction {
    /// Exact emoji key.
    pub emoji: String,
    /// Number of members who reacted.
    pub count: u32,
    /// Whether the authenticated member reacted.
    pub me: bool,
}

/// One message embed.
///
/// v1 renders only `gif`; unknown kinds are carried so a full message update
/// does not lose them accidentally, but the view ignores them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatEmbed {
    /// Embed type, for example `gif`.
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

/// Fallback title when a provider does not report one.
const GIF_FALLBACK_TITLE: &str = "GIF";

/// Fallback rating when a provider does not report one.
const GIF_FALLBACK_RATING: &str = "unrated";

impl ChatEmbed {
    /// Builds a protocol-shaped GIF embed from a validated provider result.
    pub fn gif(item: &GifItem) -> Self {
        Self {
            kind: "gif".to_owned(),
            provider: Some(item.provider.clone()),
            provider_id: Some(item.provider_id.clone()),
            url: item.url.clone(),
            preview_url: Some(item.preview_url.clone()),
            width: Some(item.width),
            height: Some(item.height),
            title: Some(
                item.title
                    .clone()
                    .unwrap_or_else(|| GIF_FALLBACK_TITLE.to_owned()),
            ),
            rating: Some(
                item.rating
                    .clone()
                    .unwrap_or_else(|| GIF_FALLBACK_RATING.to_owned()),
            ),
        }
    }

    /// Whether this is a GIF embed.
    pub fn is_gif(&self) -> bool {
        self.kind == "gif"
    }

    /// Whether the full media URL is safe for remote rendering.
    pub fn has_safe_media(&self) -> bool {
        is_https_url(&self.url) && self.preview_url.as_deref().is_some_and(is_https_url)
    }

    /// The provider attribution label, when known.
    pub fn provider_label(&self) -> Option<&str> {
        self.provider.as_deref().map(|provider| match provider {
            "klipy" => "Powered by KLIPY",
            "giphy" => "Powered by GIPHY",
            _ => "GIF",
        })
    }
}

/// One validated provider result shown in the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifItem {
    /// Provider name stored in the embed.
    pub provider: String,
    /// Provider-specific media identifier.
    pub provider_id: String,
    /// Accessible title or caption.
    pub title: Option<String>,
    /// HTTPS URL of the full media asset.
    pub url: String,
    /// HTTPS URL of a static preview image.
    pub preview_url: String,
    /// Pixel width.
    pub width: u32,
    /// Pixel height.
    pub height: u32,
    /// Provider content rating.
    pub rating: Option<String>,
}

impl GifItem {
    /// Converts the result to a message embed.
    pub fn embed(&self) -> ChatEmbed {
        ChatEmbed::gif(self)
    }
}

/// The GIF picker's active feed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GifTab {
    /// The provider's trending feed.
    #[default]
    Trending,
    /// A keyword search.
    Search,
}

/// The GIF picker load state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GifStatus {
    /// Nothing has been requested yet.
    #[default]
    Idle,
    /// A provider request is in flight.
    Loading,
    /// Results were applied, possibly empty.
    Ready,
    /// The provider request failed.
    Error {
        /// Safe, user-presentable error text.
        message: String,
    },
}

/// Pure GIF picker state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GifPickerState {
    open: bool,
    tab: GifTab,
    query: String,
    status: GifStatus,
    items: Vec<GifItem>,
    next: Option<String>,
    attribution: Option<String>,
    selected: Option<GifItem>,
}

impl GifPickerState {
    /// Whether the picker is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The active feed.
    pub fn tab(&self) -> GifTab {
        self.tab
    }

    /// The last submitted query.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The current load state.
    pub fn status(&self) -> &GifStatus {
        &self.status
    }

    /// The current result page.
    pub fn items(&self) -> &[GifItem] {
        &self.items
    }

    /// The cursor for the next page.
    pub fn next(&self) -> Option<&str> {
        self.next.as_deref()
    }

    /// The provider attribution shown in the picker.
    pub fn attribution(&self) -> Option<&str> {
        self.attribution.as_deref()
    }

    /// The selected GIF chip.
    pub fn selected(&self) -> Option<&GifItem> {
        self.selected.as_ref()
    }

    /// Opens the picker without clearing a previous selection.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Closes the picker but keeps the selected GIF.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Starts a fresh trending or search load.
    pub fn begin_load(&mut self, tab: GifTab, query: impl Into<String>) {
        self.open = true;
        self.tab = tab;
        self.query = query.into();
        self.status = GifStatus::Loading;
        self.items.clear();
        self.next = None;
        self.attribution = None;
    }

    /// Starts loading the next page without clearing the visible results.
    pub fn begin_page(&mut self) {
        self.status = GifStatus::Loading;
        self.next = None;
    }

    /// Marks a pagination request while keeping the current page visible.
    pub fn begin_more(&mut self) {
        self.open = true;
        self.status = GifStatus::Loading;
        self.next = None;
    }

    /// Applies one provider page.
    pub fn apply_results(
        &mut self,
        items: Vec<GifItem>,
        next: Option<String>,
        attribution: impl Into<String>,
        append: bool,
    ) {
        if append {
            self.items.extend(items);
        } else {
            self.items = items;
        }
        self.next = next;
        self.attribution = Some(attribution.into());
        self.status = GifStatus::Ready;
    }

    /// Applies a safe provider error.
    pub fn fail(&mut self, message: impl Into<String>) {
        self.status = GifStatus::Error {
            message: message.into(),
        };
        self.next = None;
    }

    /// Selects a GIF and closes the picker.
    pub fn select(&mut self, item: GifItem) {
        self.selected = Some(item);
        self.open = false;
    }

    /// Clears the composer GIF chip.
    pub fn clear_selected(&mut self) {
        self.selected = None;
    }

    /// Clears both the selection and the result list.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Upload state of a composer attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadState {
    /// The file is being read or uploaded.
    Uploading,
    /// The nest accepted the file and returned an attachment ID.
    Uploaded,
    /// The upload failed; the user may remove it.
    Failed,
}

/// One attachment in the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAttachment {
    /// Upload identifier generated by the view.
    pub upload_id: String,
    /// Original filename.
    pub filename: String,
    /// Declared media type.
    pub content_type: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Progress from 0 to 100.
    pub progress: u8,
    /// Upload state.
    pub state: UploadState,
    /// Server attachment ID after a successful upload.
    pub attachment_id: Option<String>,
    /// Safe failure message.
    pub error: Option<String>,
}

impl PendingAttachment {
    /// Builds an uploading attachment at zero percent.
    pub fn new(
        upload_id: impl Into<String>,
        filename: impl Into<String>,
        content_type: impl Into<String>,
        size_bytes: u64,
    ) -> Self {
        Self {
            upload_id: upload_id.into(),
            filename: filename.into(),
            content_type: content_type.into(),
            size_bytes,
            progress: 0,
            state: UploadState::Uploading,
            attachment_id: None,
            error: None,
        }
    }

    /// Human-readable size.
    pub fn size_label(&self) -> String {
        format_bytes(self.size_bytes)
    }
}

/// One rendered segment of message content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageSegment {
    /// Plain text.
    Text(String),
    /// An absolute HTTPS URL.
    Link(String),
}

/// One presentation message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    /// Server message ID or a local `local-...` ID while pending.
    pub id: String,
    /// Idempotency nonce for an optimistic send.
    pub nonce: Option<String>,
    /// Owning channel.
    pub channel_id: String,
    /// Author user ID.
    pub author_id: String,
    /// Author display name.
    pub author_name: String,
    /// Message text.
    pub content: String,
    /// Creation timestamp, RFC 3339.
    pub created_at: String,
    /// Last edit timestamp, RFC 3339.
    pub edited_at: Option<String>,
    /// Delivery state.
    pub state: ChatMessageState,
    /// Embeds rendered under the content.
    pub embeds: Vec<ChatEmbed>,
    /// Attachments rendered under the content.
    pub attachments: Vec<ChatAttachment>,
    /// Aggregated reactions.
    pub reactions: Vec<ChatReaction>,
}

impl ChatMessage {
    /// Builds a pending row for an optimistic send.
    pub fn pending(
        nonce: impl Into<String>,
        channel_id: impl Into<String>,
        author_id: impl Into<String>,
        author_name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        let nonce = nonce.into();
        Self {
            id: format!("local-{nonce}"),
            nonce: Some(nonce),
            channel_id: channel_id.into(),
            author_id: author_id.into(),
            author_name: author_name.into(),
            content: content.into(),
            created_at: now_rfc3339(),
            edited_at: None,
            state: ChatMessageState::Pending,
            embeds: Vec::new(),
            attachments: Vec::new(),
            reactions: Vec::new(),
        }
    }

    /// Whether this row is still optimistic.
    pub fn is_pending(&self) -> bool {
        self.state == ChatMessageState::Pending
    }

    /// Whether this row failed and is queued for retry.
    pub fn is_failed(&self) -> bool {
        self.state == ChatMessageState::Failed
    }

    /// Whether this row was permanently rejected by the nest.
    pub fn is_rejected(&self) -> bool {
        matches!(self.state, ChatMessageState::Rejected { .. })
    }
}

/// Main-pane chat load state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatStatus {
    /// Messages are loaded.
    #[default]
    Ready,
    /// History is loading.
    Loading {
        /// Progress text.
        message: String,
    },
    /// Loading failed.
    Error {
        /// Error text.
        message: String,
    },
}

impl ChatStatus {
    /// Builds a loading status.
    pub fn loading(message: impl Into<String>) -> Self {
        Self::Loading {
            message: message.into(),
        }
    }

    /// Builds an error status.
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }
}

/// One rendered row with grouping and unread placement decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRow {
    /// The message to draw.
    pub message: ChatMessage,
    /// Whether the avatar, name, and time header belongs on this row.
    pub show_header: bool,
    /// Whether an unread divider belongs above this row.
    pub show_unread: bool,
    /// Whether the authenticated user authored this message.
    pub is_own: bool,
}

/// Chat timeline and composer-adjacent state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatState {
    channel_id: Option<String>,
    messages: Vec<ChatMessage>,
    status: ChatStatus,
    has_more: bool,
    older_cursor: Option<String>,
    unread_boundary: Option<String>,
    own_user_id: Option<String>,
    editing: Option<String>,
    uploads: Vec<PendingAttachment>,
    reaction_target: Option<String>,
    lightbox: Option<String>,
    gif: GifPickerState,
    revealed_gifs: Vec<String>,
}

impl ChatState {
    /// Creates an empty timeline.
    pub fn new() -> Self {
        Self::default()
    }

    /// The active channel.
    pub fn channel_id(&self) -> Option<&str> {
        self.channel_id.as_deref()
    }

    /// Messages oldest to newest.
    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }

    /// Main-pane status.
    pub fn status(&self) -> &ChatStatus {
        &self.status
    }

    /// Whether older pages exist.
    pub fn has_more(&self) -> bool {
        self.has_more
    }

    /// Cursor for the next older page.
    pub fn older_cursor(&self) -> Option<&str> {
        self.older_cursor.as_deref()
    }

    /// The authenticated user's ID, when known.
    pub fn own_user_id(&self) -> Option<&str> {
        self.own_user_id.as_deref()
    }

    /// The message currently being edited.
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_deref()
    }

    /// Sets the authenticated user ID for own-message actions.
    pub fn set_own_user_id(&mut self, user_id: impl Into<String>) {
        self.own_user_id = Some(user_id.into());
    }

    /// Starts a channel load and clears the previous timeline.
    pub fn begin_channel(&mut self, channel_id: impl Into<String>) {
        self.channel_id = Some(channel_id.into());
        self.messages.clear();
        self.status = ChatStatus::loading("Loading messages…");
        self.has_more = false;
        self.older_cursor = None;
        self.unread_boundary = None;
        self.editing = None;
        self.uploads.clear();
        self.reaction_target = None;
        self.lightbox = None;
        self.gif.reset();
        self.revealed_gifs.clear();
    }

    /// Replaces the timeline with the newest page, preserving optimistic rows.
    pub fn set_history(
        &mut self,
        mut messages: Vec<ChatMessage>,
        has_more: bool,
        older_cursor: Option<String>,
    ) {
        let optimistic: Vec<ChatMessage> = self
            .messages
            .iter()
            .filter(|message| message.state != ChatMessageState::Sent)
            .cloned()
            .collect();
        let mut seen: Vec<String> = Vec::new();
        messages.retain(|message| {
            if seen.contains(&message.id) {
                false
            } else {
                seen.push(message.id.clone());
                true
            }
        });
        for message in optimistic {
            if !messages.iter().any(|existing| existing.id == message.id) {
                messages.push(message);
            }
        }
        self.messages = messages;
        self.has_more = has_more;
        self.older_cursor = older_cursor;
        self.status = ChatStatus::Ready;
    }

    /// Prepends an older page without duplicating rows.
    pub fn prepend_history(
        &mut self,
        mut older: Vec<ChatMessage>,
        has_more: bool,
        older_cursor: Option<String>,
    ) {
        older.retain(|message| {
            !self
                .messages
                .iter()
                .any(|existing| existing.id == message.id)
        });
        older.append(&mut self.messages);
        self.messages = older;
        self.has_more = has_more;
        self.older_cursor = older_cursor;
        self.status = ChatStatus::Ready;
    }

    /// Appends or replaces one authoritative message.
    pub fn append_or_replace(&mut self, message: ChatMessage) {
        if let Some(index) = self
            .messages
            .iter()
            .position(|existing| existing.id == message.id)
        {
            self.messages[index] = message;
        } else if let Some(nonce) = &message.nonce {
            if let Some(index) = self
                .messages
                .iter()
                .position(|existing| existing.nonce.as_ref() == Some(nonce))
            {
                self.messages[index] = message;
            } else {
                self.messages.push(message);
            }
        } else {
            self.messages.push(message);
        }
    }

    /// Adds a pending message.
    pub fn add_pending(&mut self, message: ChatMessage) {
        self.messages.push(message);
    }

    /// Reconciles an optimistic nonce with the authoritative message.
    pub fn confirm(&mut self, nonce: &str, message: ChatMessage) {
        let pending = self
            .messages
            .iter()
            .position(|existing| existing.nonce.as_deref() == Some(nonce));
        let duplicate = self
            .messages
            .iter()
            .position(|existing| existing.id == message.id);
        match (pending, duplicate) {
            (Some(pending), Some(duplicate)) if pending != duplicate => {
                self.messages[pending] = message;
                self.messages.remove(duplicate);
            }
            (Some(pending), _) => self.messages[pending] = message,
            (None, Some(duplicate)) => self.messages[duplicate] = message,
            (None, None) => self.messages.push(message),
        }
    }

    /// Marks a pending message as failed but keeps it in the timeline.
    pub fn mark_failed(&mut self, nonce: &str) {
        if let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.nonce.as_deref() == Some(nonce))
        {
            message.state = ChatMessageState::Failed;
        }
    }

    /// Marks a pending message permanently rejected and shows the reason.
    pub fn mark_rejected(&mut self, nonce: &str, message: impl Into<String>) {
        if let Some(pending) = self
            .messages
            .iter_mut()
            .find(|message| message.nonce.as_deref() == Some(nonce))
        {
            pending.state = ChatMessageState::Rejected {
                message: message.into(),
            };
        }
    }

    /// Removes a message by ID.
    pub fn remove(&mut self, message_id: &str) -> bool {
        let before = self.messages.len();
        self.messages.retain(|message| message.id != message_id);
        before != self.messages.len()
    }

    /// Applies an optimistic edit.
    pub fn apply_edit(&mut self, message_id: &str, content: impl Into<String>) -> bool {
        if let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.id == message_id)
        {
            message.content = content.into();
            message.edited_at = Some(now_rfc3339());
            true
        } else {
            false
        }
    }

    /// Applies a prune boundary. Returns false when the boundary is not cached.
    pub fn prune_before(&mut self, boundary: Option<&str>) -> bool {
        let keep_from = match boundary {
            None => {
                self.messages
                    .retain(|message| message.state != ChatMessageState::Sent);
                return true;
            }
            Some(boundary) => match self
                .messages
                .iter()
                .position(|message| message.id == boundary)
            {
                Some(index) => index,
                None => return false,
            },
        };
        let optimistic: Vec<ChatMessage> = self
            .messages
            .iter()
            .filter(|message| message.state != ChatMessageState::Sent)
            .cloned()
            .collect();
        self.messages.drain(..keep_from);
        self.messages.extend(optimistic);
        true
    }

    /// Sets the unread divider message.
    pub fn set_unread_boundary(&mut self, message_id: Option<String>) {
        self.unread_boundary = message_id;
    }

    /// The unread divider message.
    pub fn unread_boundary(&self) -> Option<&str> {
        self.unread_boundary.as_deref()
    }

    /// Starts editing a message.
    pub fn begin_edit(&mut self, message_id: impl Into<String>) {
        self.editing = Some(message_id.into());
    }

    /// Clears the edit state.
    pub fn cancel_edit(&mut self) {
        self.editing = None;
    }

    /// Replaces the load status.
    pub fn set_status(&mut self, status: ChatStatus) {
        self.status = status;
    }

    /// Composer attachments in upload order.
    pub fn uploads(&self) -> &[PendingAttachment] {
        &self.uploads
    }

    /// Adds or replaces an uploading attachment.
    pub fn add_upload(&mut self, attachment: PendingAttachment) {
        if let Some(existing) = self
            .uploads
            .iter_mut()
            .find(|existing| existing.upload_id == attachment.upload_id)
        {
            *existing = attachment;
        } else {
            self.uploads.push(attachment);
        }
    }

    /// Fills in metadata read by the app after the view queued an upload.
    pub fn set_upload_metadata(
        &mut self,
        upload_id: &str,
        filename: impl Into<String>,
        content_type: impl Into<String>,
        size_bytes: u64,
    ) {
        if let Some(upload) = self
            .uploads
            .iter_mut()
            .find(|upload| upload.upload_id == upload_id)
        {
            upload.filename = filename.into();
            upload.content_type = content_type.into();
            upload.size_bytes = size_bytes;
        }
    }

    /// Sets an upload's progress, clamped to 0-100.
    pub fn set_upload_progress(&mut self, upload_id: &str, progress: u8) {
        if let Some(upload) = self
            .uploads
            .iter_mut()
            .find(|upload| upload.upload_id == upload_id)
        {
            upload.progress = progress.min(100);
        }
    }

    /// Marks an upload complete with its server attachment ID.
    pub fn complete_upload(&mut self, upload_id: &str, attachment_id: impl Into<String>) {
        if let Some(upload) = self
            .uploads
            .iter_mut()
            .find(|upload| upload.upload_id == upload_id)
        {
            upload.progress = 100;
            upload.state = UploadState::Uploaded;
            upload.attachment_id = Some(attachment_id.into());
            upload.error = None;
        }
    }

    /// Marks an upload failed.
    pub fn fail_upload(&mut self, upload_id: &str, message: impl Into<String>) {
        if let Some(upload) = self
            .uploads
            .iter_mut()
            .find(|upload| upload.upload_id == upload_id)
        {
            upload.state = UploadState::Failed;
            upload.error = Some(message.into());
        }
    }

    /// Removes an upload from the composer.
    pub fn remove_upload(&mut self, upload_id: &str) {
        self.uploads.retain(|upload| upload.upload_id != upload_id);
    }

    /// Whether every composer attachment is uploaded and at least one exists.
    pub fn uploads_ready(&self) -> bool {
        !self.uploads.is_empty()
            && self
                .uploads
                .iter()
                .all(|upload| upload.state == UploadState::Uploaded)
    }

    /// Whether any attachment is still uploading.
    pub fn is_uploading(&self) -> bool {
        self.uploads
            .iter()
            .any(|upload| upload.state == UploadState::Uploading)
    }

    /// Server IDs for completed uploads.
    pub fn attachment_ids(&self) -> Vec<String> {
        self.uploads
            .iter()
            .filter_map(|upload| upload.attachment_id.clone())
            .collect()
    }

    /// Clears completed uploads after a successful send.
    pub fn clear_uploads(&mut self) {
        self.uploads.clear();
    }

    /// The GIF picker state.
    pub fn gif(&self) -> &GifPickerState {
        &self.gif
    }

    /// Opens the GIF picker.
    pub fn open_gif_picker(&mut self) {
        self.gif.open();
    }

    /// Closes the GIF picker without clearing the selection.
    pub fn close_gif_picker(&mut self) {
        self.gif.close();
    }

    /// Starts a trending or search load.
    pub fn begin_gif_load(&mut self, tab: GifTab, query: impl Into<String>) {
        self.gif.begin_load(tab, query);
    }

    /// Starts loading the next GIF page without clearing the visible results.
    pub fn begin_gif_page(&mut self) {
        self.gif.begin_page();
    }

    /// Requests the next page without clearing the current results.
    pub fn begin_gif_more(&mut self) {
        self.gif.begin_more();
    }

    /// Applies a provider page.
    pub fn apply_gif_results(
        &mut self,
        items: Vec<GifItem>,
        next: Option<String>,
        attribution: impl Into<String>,
        append: bool,
    ) {
        self.gif.apply_results(items, next, attribution, append);
    }

    /// Applies a provider error.
    pub fn fail_gif_load(&mut self, message: impl Into<String>) {
        self.gif.fail(message);
    }

    /// Selects a GIF for the next message.
    pub fn select_gif(&mut self, item: GifItem) {
        self.gif.select(item);
    }

    /// Clears the composer GIF chip.
    pub fn clear_selected_gif(&mut self) {
        self.gif.clear_selected();
    }

    /// The selected GIF, when one is queued.
    pub fn selected_gif(&self) -> Option<&GifItem> {
        self.gif.selected()
    }

    /// The protocol embed for the selected GIF.
    pub fn selected_gif_embed(&self) -> Option<ChatEmbed> {
        self.gif.selected().map(GifItem::embed)
    }

    /// Whether a message has enough content to send.
    pub fn can_send(&self, content: &str) -> bool {
        !content.trim().is_empty()
            || !self.attachment_ids().is_empty()
            || self.gif.selected().is_some()
    }

    /// Revealed GIF keys in `message_id:index` form.
    pub fn revealed_gifs(&self) -> &[String] {
        &self.revealed_gifs
    }

    /// Whether a GIF embed has been explicitly revealed in a message.
    pub fn is_gif_revealed(&self, message_id: &str, index: usize) -> bool {
        let key = gif_reveal_key(message_id, index);
        self.revealed_gifs.contains(&key)
    }

    /// Reveals one GIF embed without loading anything by itself.
    pub fn reveal_gif(&mut self, message_id: &str, index: usize) {
        let key = gif_reveal_key(message_id, index);
        if !self.revealed_gifs.contains(&key) {
            self.revealed_gifs.push(key);
        }
    }

    /// The reveal keys for GIFs explicitly loaded in the timeline.
    pub fn revealed_gif_keys(&self) -> &[String] {
        &self.revealed_gifs
    }

    /// Adds one to an existing reaction or creates it for the current user.
    pub fn add_reaction(&mut self, message_id: &str, emoji: &str) {
        if let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.id == message_id)
        {
            if let Some(reaction) = message
                .reactions
                .iter_mut()
                .find(|reaction| reaction.emoji == emoji)
            {
                if !reaction.me {
                    reaction.count = reaction.count.saturating_add(1);
                    reaction.me = true;
                }
            } else {
                message.reactions.push(ChatReaction {
                    emoji: emoji.to_owned(),
                    count: 1,
                    me: true,
                });
            }
        }
    }

    /// Removes the current user's reaction and drops a zero-count summary.
    pub fn remove_reaction(&mut self, message_id: &str, emoji: &str) {
        if let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.id == message_id)
        {
            if let Some(reaction) = message
                .reactions
                .iter_mut()
                .find(|reaction| reaction.emoji == emoji)
            {
                if reaction.me {
                    reaction.count = reaction.count.saturating_sub(1);
                    reaction.me = false;
                }
                if reaction.count == 0 {
                    message.reactions.retain(|reaction| reaction.emoji != emoji);
                }
            }
        }
    }

    /// Replaces one message's aggregated reactions.
    pub fn set_reactions(&mut self, message_id: &str, reactions: Vec<ChatReaction>) {
        if let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.id == message_id)
        {
            message.reactions = reactions;
        }
    }

    /// The message whose emoji picker is open.
    pub fn reaction_target(&self) -> Option<&str> {
        self.reaction_target.as_deref()
    }

    /// Opens the emoji picker for a message.
    pub fn open_reaction_picker(&mut self, message_id: impl Into<String>) {
        self.reaction_target = Some(message_id.into());
    }

    /// Closes the emoji picker.
    pub fn close_reaction_picker(&mut self) {
        self.reaction_target = None;
    }

    /// The image path shown in the lightbox.
    pub fn lightbox(&self) -> Option<&str> {
        self.lightbox.as_deref()
    }

    /// Opens the lightbox for a local preview path.
    pub fn open_lightbox(&mut self, path: impl Into<String>) {
        self.lightbox = Some(path.into());
    }

    /// Closes the lightbox.
    pub fn close_lightbox(&mut self) {
        self.lightbox = None;
    }

    /// Stores a downloaded preview path on every copy of an attachment.
    pub fn set_attachment_preview(&mut self, attachment_id: &str, path: &str) {
        for message in &mut self.messages {
            for attachment in &mut message.attachments {
                if attachment.id == attachment_id {
                    attachment.preview_path = Some(path.to_owned());
                }
            }
        }
    }

    /// Whether a message belongs to the authenticated user.
    pub fn is_own(&self, message: &ChatMessage) -> bool {
        self.own_user_id
            .as_deref()
            .is_some_and(|user_id| message.author_id == user_id)
    }

    /// Rows with grouping and the unread divider resolved.
    pub fn rows(&self) -> Vec<ChatRow> {
        let mut rows = Vec::with_capacity(self.messages.len());
        for (index, message) in self.messages.iter().enumerate() {
            let show_header = index == 0
                || !self.messages[index - 1].author_id.eq(&message.author_id)
                || self.messages[index - 1].is_failed()
                || message.is_failed()
                || self.messages[index - 1].is_rejected()
                || message.is_rejected()
                || !within_grouping_window(
                    &self.messages[index - 1].created_at,
                    &message.created_at,
                );
            let show_unread = self.unread_boundary.as_deref() == Some(message.id.as_str());
            rows.push(ChatRow {
                message: message.clone(),
                show_header,
                show_unread,
                is_own: self.is_own(message),
            });
        }
        rows
    }
}

fn within_grouping_window(previous: &str, current: &str) -> bool {
    let Ok(previous) = OffsetDateTime::parse(previous, &Rfc3339) else {
        return false;
    };
    let Ok(current) = OffsetDateTime::parse(current, &Rfc3339) else {
        return false;
    };
    let delta = (current - previous).whole_seconds().abs();
    delta <= GROUP_WINDOW_SECONDS
}

/// Formats an RFC 3339 timestamp as `HH:MM`.
pub fn format_clock(value: &str) -> String {
    OffsetDateTime::parse(value, &Rfc3339)
        .map(|time| format!("{:02}:{:02}", time.hour(), time.minute()))
        .unwrap_or_else(|_| "--:--".to_owned())
}

fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

static NONCE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Generates a printable ASCII idempotency nonce, 16–128 characters.
pub fn new_nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let counter = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:032x}{counter:016x}")
}

fn gif_reveal_key(message_id: &str, index: usize) -> String {
    format!("{message_id}:{index}")
}

/// Whether a string is an absolute HTTPS URL without credentials or spaces.
pub fn is_https_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    if value.len() > 2048
        || rest
            .chars()
            .any(|value| value.is_control() || value.is_whitespace())
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty() && !authority.contains('@')
}

/// Splits message content into plain text and absolute HTTPS links.
pub fn split_links(content: &str) -> Vec<MessageSegment> {
    let mut segments = Vec::new();
    let mut remaining = content;
    while let Some(start) = remaining.find("https://") {
        if start > 0 {
            segments.push(MessageSegment::Text(remaining[..start].to_owned()));
        }
        let candidate = &remaining[start..];
        let end = candidate
            .char_indices()
            .find(|(_, character)| {
                character.is_whitespace() || matches!(character, ')' | ']' | '>' | '"' | '\'')
            })
            .map(|(index, _)| index)
            .unwrap_or(candidate.len());
        let mut link = &candidate[..end];
        link = link.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        if link.len() <= "https://".len() {
            segments.push(MessageSegment::Text(remaining[..start + end].to_owned()));
            remaining = &remaining[start + end..];
            continue;
        }
        segments.push(MessageSegment::Link(link.to_owned()));
        remaining = &candidate[link.len()..];
    }
    if !remaining.is_empty() {
        segments.push(MessageSegment::Text(remaining.to_owned()));
    }
    segments
}

/// Formats a byte count for a compact file card.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{:.1} KiB", bytes as f64 / 1024.0);
    }
    if bytes < 1024 * 1024 * 1024 {
        return format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0));
    }
    format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(id: &str, author: &str, content: &str, created_at: &str) -> ChatMessage {
        ChatMessage {
            id: id.to_owned(),
            nonce: None,
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            author_id: author.to_owned(),
            author_name: author.to_owned(),
            content: content.to_owned(),
            created_at: created_at.to_owned(),
            edited_at: None,
            state: ChatMessageState::Sent,
            embeds: Vec::new(),
            attachments: Vec::new(),
            reactions: Vec::new(),
        }
    }

    #[test]
    fn rows_group_same_author_within_five_minutes() {
        let mut chat = ChatState::new();
        chat.set_history(
            vec![
                sent("msg_1", "usr_a", "one", "2026-12-09T12:00:00.000Z"),
                sent("msg_2", "usr_a", "two", "2026-12-09T12:04:00.000Z"),
                sent("msg_3", "usr_a", "three", "2026-12-09T12:10:00.000Z"),
                sent("msg_4", "usr_b", "four", "2026-12-09T12:10:01.000Z"),
            ],
            false,
            None,
        );
        let rows = chat.rows();
        assert!(rows[0].show_header);
        assert!(!rows[1].show_header);
        assert!(rows[2].show_header);
        assert!(rows[3].show_header);
    }

    #[test]
    fn clock_format_uses_utc_hours_and_minutes() {
        assert_eq!(format_clock("2026-12-09T05:07:00.000Z"), "05:07");
        assert_eq!(format_clock("not-a-time"), "--:--");
    }

    #[test]
    fn pending_send_is_replaced_by_nonce() {
        let mut chat = ChatState::new();
        chat.begin_channel("chn_01ARZ3NDEKTSV4RRFFQ69G5FAV");
        let pending = ChatMessage::pending("nonce-0123456789", "chn_1", "usr_a", "Ada", "hello");
        chat.add_pending(pending.clone());
        let mut confirmed = sent(
            "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "usr_a",
            "hello",
            "2026-12-09T12:00:00.000Z",
        );
        confirmed.nonce = pending.nonce.clone();
        chat.confirm("nonce-0123456789", confirmed);
        assert_eq!(chat.messages().len(), 1);
        assert_eq!(chat.messages()[0].state, ChatMessageState::Sent);
        assert_eq!(chat.messages()[0].id, "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV");
    }

    #[test]
    fn failed_sends_are_kept_for_retry() {
        let mut chat = ChatState::new();
        chat.begin_channel("chn_1");
        chat.add_pending(ChatMessage::pending(
            "nonce-0123456789",
            "chn_1",
            "usr_a",
            "Ada",
            "hello",
        ));
        chat.mark_failed("nonce-0123456789");
        assert!(chat.messages()[0].is_failed());
        assert!(chat.rows()[0].show_header);
    }

    #[test]
    fn rejected_sends_show_a_reason_without_retrying() {
        let mut chat = ChatState::new();
        chat.begin_channel("chn_1");
        chat.add_pending(ChatMessage::pending(
            "nonce-0123456789",
            "chn_1",
            "usr_a",
            "Ada",
            "hello",
        ));
        chat.mark_rejected("nonce-0123456789", "The server rejected the request.");
        assert!(chat.messages()[0].is_rejected());
        assert!(matches!(
            chat.messages()[0].state,
            ChatMessageState::Rejected { .. }
        ));
        assert!(chat.rows()[0].show_header);
    }

    #[test]
    fn history_reload_preserves_pending_rows() {
        let mut chat = ChatState::new();
        chat.begin_channel("chn_1");
        chat.add_pending(ChatMessage::pending(
            "nonce-0123456789",
            "chn_1",
            "usr_a",
            "Ada",
            "hello",
        ));
        chat.set_history(
            vec![sent("msg_1", "usr_b", "cached", "2026-12-09T12:00:00.000Z")],
            true,
            Some("older".to_owned()),
        );
        assert_eq!(chat.messages().len(), 2);
        assert_eq!(chat.messages()[1].state, ChatMessageState::Pending);
        assert_eq!(chat.older_cursor(), Some("older"));
    }

    #[test]
    fn older_pages_do_not_duplicate_messages() {
        let mut chat = ChatState::new();
        chat.set_history(
            vec![sent("msg_2", "usr_a", "two", "2026-12-09T12:00:02.000Z")],
            true,
            Some("older".to_owned()),
        );
        chat.prepend_history(
            vec![
                sent("msg_1", "usr_a", "one", "2026-12-09T12:00:01.000Z"),
                sent("msg_2", "usr_a", "two", "2026-12-09T12:00:02.000Z"),
            ],
            false,
            None,
        );
        assert_eq!(
            chat.messages()
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["one", "two"]
        );
    }

    #[test]
    fn prune_keeps_the_boundary_and_newer_rows() {
        let mut chat = ChatState::new();
        chat.set_history(
            vec![
                sent("msg_1", "usr_a", "one", "2026-12-09T12:00:01.000Z"),
                sent("msg_2", "usr_a", "two", "2026-12-09T12:00:02.000Z"),
                sent("msg_3", "usr_a", "three", "2026-12-09T12:00:03.000Z"),
            ],
            false,
            None,
        );
        assert!(chat.prune_before(Some("msg_2")));
        assert_eq!(
            chat.messages()
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["two", "three"]
        );
        assert!(!chat.prune_before(Some("missing")));
        assert!(chat.prune_before(None));
        assert!(chat.messages().is_empty());
    }

    #[test]
    fn uploads_track_progress_failure_and_sendable_ids() {
        let mut chat = ChatState::new();
        assert!(!chat.uploads_ready());
        chat.add_upload(PendingAttachment::new(
            "upload-1",
            "photo.png",
            "image/png",
            2048,
        ));
        chat.add_upload(PendingAttachment::new(
            "upload-2",
            "notes.txt",
            "text/plain",
            10,
        ));
        assert!(chat.is_uploading());
        assert!(!chat.uploads_ready());
        chat.set_upload_progress("upload-1", 140);
        assert_eq!(chat.uploads()[0].progress, 100);
        chat.complete_upload("upload-1", "att_1");
        assert!(chat.is_uploading());
        assert!(!chat.uploads_ready());
        assert_eq!(chat.attachment_ids(), vec!["att_1".to_owned()]);
        chat.fail_upload("upload-2", "too large");
        assert_eq!(chat.uploads()[1].state, UploadState::Failed);
        assert!(!chat.uploads_ready());
        chat.remove_upload("upload-2");
        assert!(chat.uploads_ready());
        assert_eq!(chat.attachment_ids(), vec!["att_1".to_owned()]);
        chat.clear_uploads();
        assert!(chat.uploads().is_empty());
    }

    #[test]
    fn reactions_toggle_counts_and_drop_zero_summaries() {
        let mut chat = ChatState::new();
        chat.begin_channel("chn_1");
        chat.set_history(
            vec![sent("msg_1", "usr_1", "hi", "2026-12-09T12:00:00.000Z")],
            false,
            None,
        );
        chat.add_reaction("msg_1", "👍");
        assert_eq!(
            chat.messages()[0].reactions,
            vec![ChatReaction {
                emoji: "👍".to_owned(),
                count: 1,
                me: true
            }]
        );
        chat.add_reaction("msg_1", "👍");
        assert_eq!(chat.messages()[0].reactions[0].count, 1);
        chat.remove_reaction("msg_1", "👍");
        assert!(chat.messages()[0].reactions.is_empty());
        chat.remove_reaction("msg_1", "👍");

        chat.set_reactions(
            "msg_1",
            vec![ChatReaction {
                emoji: "❤️".to_owned(),
                count: 3,
                me: false,
            }],
        );
        assert_eq!(chat.messages()[0].reactions[0].count, 3);
    }

    #[test]
    fn picker_lightbox_and_preview_paths_are_state_only() {
        let mut chat = ChatState::new();
        chat.begin_channel("chn_1");
        let mut message = sent("msg_1", "usr_1", "hi", "2026-12-09T12:00:00.000Z");
        message.attachments.push(ChatAttachment {
            id: "att_1".to_owned(),
            filename: "photo.png".to_owned(),
            content_type: "image/png".to_owned(),
            size_bytes: 2048,
            width: Some(64),
            height: Some(64),
            url: "/api/v1/attachments/att_1".to_owned(),
            preview_path: None,
        });
        chat.set_history(vec![message], false, None);

        chat.open_reaction_picker("msg_1");
        assert_eq!(chat.reaction_target(), Some("msg_1"));
        chat.close_reaction_picker();
        assert!(chat.reaction_target().is_none());

        chat.set_attachment_preview("att_1", "/tmp/preview.png");
        assert_eq!(
            chat.messages()[0].attachments[0].preview_path.as_deref(),
            Some("/tmp/preview.png")
        );
        chat.open_lightbox("/tmp/preview.png");
        assert_eq!(chat.lightbox(), Some("/tmp/preview.png"));
        chat.close_lightbox();
        assert!(chat.lightbox().is_none());
        assert!(chat.messages()[0].attachments[0].is_image());
        assert_eq!(chat.messages()[0].attachments[0].size_label(), "2.0 KiB");
    }

    #[test]
    fn links_split_only_on_https_and_trim_punctuation() {
        assert_eq!(
            split_links("see https://example.test/a, and https://example.test/b."),
            vec![
                MessageSegment::Text("see ".to_owned()),
                MessageSegment::Link("https://example.test/a".to_owned()),
                MessageSegment::Text(", and ".to_owned()),
                MessageSegment::Link("https://example.test/b".to_owned()),
                MessageSegment::Text(".".to_owned()),
            ]
        );
        assert_eq!(
            split_links("http://insecure.test and ftp://x"),
            vec![MessageSegment::Text(
                "http://insecure.test and ftp://x".to_owned()
            )]
        );
        assert_eq!(
            split_links("(https://example.test/a)"),
            vec![
                MessageSegment::Text("(".to_owned()),
                MessageSegment::Link("https://example.test/a".to_owned()),
                MessageSegment::Text(")".to_owned()),
            ]
        );
        assert!(split_links("").is_empty());
    }

    #[test]
    fn unread_boundary_marks_one_row() {
        let mut chat = ChatState::new();
        chat.set_history(
            vec![
                sent("msg_1", "usr_a", "one", "2026-12-09T12:00:01.000Z"),
                sent("msg_2", "usr_a", "two", "2026-12-09T12:00:02.000Z"),
            ],
            false,
            None,
        );
        chat.set_unread_boundary(Some("msg_2".to_owned()));
        let rows = chat.rows();
        assert!(!rows[0].show_unread);
        assert!(rows[1].show_unread);
    }

    #[test]
    fn own_messages_require_the_authenticated_user_id() {
        let mut chat = ChatState::new();
        let message = sent("msg_1", "usr_a", "hello", "2026-12-09T12:00:00.000Z");
        assert!(!chat.is_own(&message));
        chat.set_own_user_id("usr_a");
        assert!(chat.is_own(&message));
    }

    #[test]
    fn nonces_are_printable_and_unique() {
        let first = new_nonce();
        let second = new_nonce();
        assert!((16..=128).contains(&first.len()));
        assert!(first.bytes().all(|byte| (0x20..=0x7e).contains(&byte)));
        assert_ne!(first, second);
    }

    fn gif_item() -> GifItem {
        GifItem {
            provider: "klipy".to_owned(),
            provider_id: "gif-1".to_owned(),
            title: Some("Excited".to_owned()),
            url: "https://static.klipy.test/full.gif".to_owned(),
            preview_url: "https://static.klipy.test/preview.jpg".to_owned(),
            width: 320,
            height: 180,
            rating: None,
        }
    }

    #[test]
    fn gif_picker_loads_selects_and_clears() {
        let mut chat = ChatState::new();
        assert!(!chat.gif().is_open());
        chat.open_gif_picker();
        assert!(chat.gif().is_open());

        chat.begin_gif_load(GifTab::Search, "cats");
        assert_eq!(chat.gif().status(), &GifStatus::Loading);
        assert_eq!(chat.gif().tab(), GifTab::Search);
        assert_eq!(chat.gif().query(), "cats");

        chat.apply_gif_results(
            vec![gif_item()],
            Some("2".to_owned()),
            "Powered by KLIPY",
            false,
        );
        assert_eq!(chat.gif().status(), &GifStatus::Ready);
        assert_eq!(chat.gif().items().len(), 1);
        assert_eq!(chat.gif().next(), Some("2"));
        assert_eq!(chat.gif().attribution(), Some("Powered by KLIPY"));

        chat.select_gif(gif_item());
        assert!(!chat.gif().is_open());
        assert_eq!(
            chat.selected_gif().map(|item| item.provider_id.as_str()),
            Some("gif-1")
        );
        assert!(chat.can_send(""));
        let embed = chat.selected_gif_embed().expect("embed");
        assert_eq!(embed.kind, "gif");
        assert_eq!(embed.provider.as_deref(), Some("klipy"));
        assert_eq!(embed.rating.as_deref(), Some("unrated"));
        assert!(embed.has_safe_media());

        chat.clear_selected_gif();
        assert!(chat.selected_gif().is_none());
        assert!(!chat.can_send(""));

        chat.begin_gif_load(GifTab::Trending, "");
        chat.fail_gif_load("The GIF provider is unavailable right now.");
        assert!(matches!(chat.gif().status(), GifStatus::Error { .. }));
    }

    #[test]
    fn gif_embeds_fill_missing_title_and_rating() {
        let item = GifItem {
            provider: "klipy".to_owned(),
            provider_id: "gif-2".to_owned(),
            title: None,
            url: "https://static.klipy.test/full.gif".to_owned(),
            preview_url: "https://static.klipy.test/preview.jpg".to_owned(),
            width: 320,
            height: 180,
            rating: None,
        };
        let embed = item.embed();
        assert_eq!(embed.title.as_deref(), Some("GIF"));
        assert_eq!(embed.rating.as_deref(), Some("unrated"));
    }

    #[test]
    fn changing_channels_clears_gif_state() {
        let mut chat = ChatState::new();
        chat.select_gif(gif_item());
        chat.reveal_gif("msg_1", 0);
        chat.begin_channel("chn_2");
        assert!(chat.selected_gif().is_none());
        assert!(!chat.is_gif_revealed("msg_1", 0));
        assert!(!chat.gif().is_open());
    }

    #[test]
    fn gif_reveal_state_is_scoped_to_message_and_index() {
        let mut chat = ChatState::new();
        assert!(!chat.is_gif_revealed("msg_1", 0));
        chat.reveal_gif("msg_1", 0);
        chat.reveal_gif("msg_1", 0);
        assert!(chat.is_gif_revealed("msg_1", 0));
        assert!(!chat.is_gif_revealed("msg_1", 1));
        assert!(!chat.is_gif_revealed("msg_2", 0));
    }

    #[test]
    fn https_media_validation_rejects_unsafe_urls() {
        assert!(is_https_url("https://static.klipy.test/full.gif"));
        assert!(!is_https_url("http://static.klipy.test/full.gif"));
        assert!(!is_https_url(
            "https://user:pass@static.klipy.test/full.gif"
        ));
        assert!(!is_https_url("https://"));
        assert!(!is_https_url("https://static.klipy.test/a b.gif"));
        let mut embed = ChatEmbed::gif(&gif_item());
        assert!(embed.has_safe_media());
        embed.url = "http://static.klipy.test/full.gif".to_owned();
        assert!(!embed.has_safe_media());
    }
}
