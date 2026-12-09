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

//! Native desktop notifications.
//!
//! The chat worker decides whether a message is new and belongs to an inactive
//! channel; this module only applies the user's desktop-notification toggle and
//! hands accepted messages to a dedicated thread. The thread calls
//! `notify-rust`, which may block on D-Bus or the platform notification center,
//! so the foreground and Tokio workers never wait for it.
//!
//! Notification bodies contain the author name and message text by design.
//! Nothing is logged when a notification is accepted, and the text is never
//! sent to a server.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
};

use tracing::debug;

/// The maximum number of message characters shown in a notification body.
pub const MAX_BODY_CHARS: usize = 200;

/// One incoming message eligible for a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationMessage {
    /// Owning channel.
    pub channel_id: String,
    /// Author user ID.
    pub author_id: String,
    /// Author display name.
    pub author_name: String,
    /// Message text.
    pub content: String,
}

/// Pure policy for whether an incoming message should notify.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotificationPolicy {
    /// Whether the user enabled desktop notifications.
    pub enabled: bool,
}

impl NotificationPolicy {
    /// Decides whether a message should produce a desktop notification.
    ///
    /// The chat worker only emits incoming events for created messages; these
    /// checks are a second guard so a future caller cannot notify the active
    /// channel, the author's own messages, or disabled notifications.
    pub fn should_notify(
        self,
        message: &NotificationMessage,
        active_channel: Option<&str>,
        own_user_id: &str,
        created: bool,
    ) -> bool {
        self.enabled
            && created
            && message.author_id != own_user_id
            && active_channel != Some(message.channel_id.as_str())
    }
}

/// Shortens a message for a notification body.
///
/// Newlines and runs of whitespace become single spaces so the platform
/// notification does not grow an unbounded multi-line body.
pub fn notification_body(content: &str) -> String {
    let mut body = String::new();
    let mut pending_space = false;
    for character in content.chars() {
        if body.chars().count() >= MAX_BODY_CHARS {
            body.push('…');
            break;
        }
        if character.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space && !body.is_empty() {
            body.push(' ');
        }
        pending_space = false;
        body.push(character);
    }
    body
}

/// A non-blocking desktop notification handle.
#[derive(Clone)]
pub struct Notifier {
    enabled: Arc<AtomicBool>,
    sender: Option<mpsc::Sender<NotificationMessage>>,
}

impl Notifier {
    /// Creates a notifier with a worker thread.
    pub fn spawn(enabled: bool) -> Self {
        let enabled = Arc::new(AtomicBool::new(enabled));
        let (sender, receiver) = mpsc::channel();
        let thread_enabled = enabled.clone();
        let _ = thread::Builder::new()
            .name("huginn-notify".to_owned())
            .spawn(move || {
                while let Ok(message) = receiver.recv() {
                    if !thread_enabled.load(Ordering::Relaxed) {
                        continue;
                    }
                    show(&message);
                }
            });
        Self {
            enabled,
            sender: Some(sender),
        }
    }

    /// Creates a notifier that never shows anything.
    pub fn disabled() -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)),
            sender: None,
        }
    }

    /// Updates the desktop-notification toggle.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// Whether notifications are currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Queues one notification. Returns `false` when disabled or unavailable.
    pub fn notify(&self, message: NotificationMessage) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let Some(sender) = &self.sender else {
            return false;
        };
        sender.send(message).is_ok()
    }
}

fn show(message: &NotificationMessage) {
    let body = format!(
        "{}: {}",
        message.author_name,
        notification_body(&message.content)
    );
    let mut notification = notify_rust::Notification::new();
    notification.summary("New Huginn message").body(&body);
    #[cfg(not(target_os = "macos"))]
    notification.app_id("network.huginn.Huginn");
    let result = notification.show();
    if let Err(error) = result {
        debug!(%error, "desktop notification could not be shown");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(author_id: &str, channel_id: &str) -> NotificationMessage {
        NotificationMessage {
            channel_id: channel_id.to_owned(),
            author_id: author_id.to_owned(),
            author_name: "Ada".to_owned(),
            content: "hello".to_owned(),
        }
    }

    #[test]
    fn policy_excludes_disabled_active_and_own_messages() {
        let policy = NotificationPolicy { enabled: true };
        let incoming = message("usr_other", "chn_1");
        assert!(policy.should_notify(&incoming, Some("chn_2"), "usr_me", true));
        assert!(!policy.should_notify(&incoming, Some("chn_1"), "usr_me", true));
        assert!(!policy.should_notify(&incoming, Some("chn_2"), "usr_other", true));
        assert!(!policy.should_notify(&incoming, Some("chn_2"), "usr_me", false));
        let disabled = NotificationPolicy { enabled: false };
        assert!(!disabled.should_notify(&incoming, Some("chn_2"), "usr_me", true));
    }

    #[test]
    fn bodies_are_bounded_and_flatten_whitespace() {
        assert_eq!(notification_body("hello\nworld"), "hello world");
        let long = "x".repeat(MAX_BODY_CHARS + 50);
        let body = notification_body(&long);
        assert_eq!(body.chars().count(), MAX_BODY_CHARS + 1);
        assert!(body.ends_with('…'));
    }

    #[test]
    fn disabled_notifier_drops_messages() {
        let notifier = Notifier::disabled();
        assert!(!notifier.is_enabled());
        assert!(!notifier.notify(message("usr_other", "chn_1")));
        notifier.set_enabled(true);
        assert!(notifier.is_enabled());
        assert!(!notifier.notify(message("usr_other", "chn_1")));
    }

    #[test]
    fn spawned_notifier_accepts_enabled_messages() {
        let notifier = Notifier::spawn(false);
        assert!(!notifier.notify(message("usr_other", "chn_1")));
        notifier.set_enabled(true);
        assert!(notifier.notify(message("usr_other", "chn_1")));
        notifier.set_enabled(false);
        assert!(!notifier.notify(message("usr_other", "chn_1")));
    }
}
