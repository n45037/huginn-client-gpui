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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatMessageState {
    /// Confirmed by the nest.
    Sent,
    /// An optimistic send still in the outbox.
    Pending,
    /// A send that failed and is waiting for retry.
    Failed,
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
                || self.messages[index - 1].state == ChatMessageState::Failed
                || message.state == ChatMessageState::Failed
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
}
