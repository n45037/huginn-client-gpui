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

//! Pure shell and navigation state.
//!
//! The shell is presentational. This module owns selection, layout decisions,
//! and connection status so the GPUI view stays a thin renderer and every rule
//! can be tested without a window.
//!
//! Channel and nest identifiers arrive with the gateway and cache chunks. Until
//! then selection is index-based and the protocol shapes are not invented here.

use serde::{Deserialize, Serialize};

/// One nest remembered in the shell's server rail.
///
/// Only the public origin and display name are stored. Tokens and other secrets
/// stay in the session vault and are never part of this record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownNest {
    /// Canonical nest origin, for example `https://nest.example/`.
    pub url: String,
    /// Display name shown by the rail and the add-nest flow.
    pub name: String,
}

impl KnownNest {
    /// Builds a remembered nest.
    pub fn new(url: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            name: name.into(),
        }
    }

    /// Whether two records point at the same origin.
    pub fn same_origin(&self, url: &str) -> bool {
        self.url.trim_end_matches('/') == url.trim_end_matches('/')
    }
}

/// A summary of the authenticated session shown in the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionProfile {
    /// Display name of the signed-in user.
    pub user: String,
    /// Display name of the nest.
    pub nest: String,
    /// Human-readable negotiated protocol versions.
    pub versions: String,
}

impl SessionProfile {
    /// Builds a profile from the authenticated session summary.
    pub fn new(
        user: impl Into<String>,
        nest: impl Into<String>,
        versions: impl Into<String>,
    ) -> Self {
        Self {
            user: user.into(),
            nest: nest.into(),
            versions: versions.into(),
        }
    }
}

/// Gateway connection state reflected by the shell banner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectionState {
    /// Connected and receiving events.
    Online,
    /// The first connection is in progress.
    Connecting,
    /// A previous connection was lost and a retry is running.
    Reconnecting,
    /// No connection is open.
    #[default]
    Offline,
    /// The nest and client have no common protocol version.
    Incompatible,
}

impl ConnectionState {
    /// Short label shown in the banner.
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Connected",
            Self::Connecting => "Connecting…",
            Self::Reconnecting => "Reconnecting…",
            Self::Offline => "Offline",
            Self::Incompatible => "Incompatible nest",
        }
    }

    /// Whether the banner should occupy space.
    ///
    /// The online state is silent; the shell already shows live data.
    pub fn is_banner_visible(self) -> bool {
        !matches!(self, Self::Online)
    }

    /// Whether the connection is currently usable.
    pub fn is_online(self) -> bool {
        matches!(self, Self::Online)
    }

    /// One-line explanation shown in the banner.
    pub fn detail(self) -> &'static str {
        match self {
            Self::Online => "Live updates are flowing.",
            Self::Connecting => "Opening the gateway connection.",
            Self::Reconnecting => "The connection was interrupted; retrying.",
            Self::Offline => "Not connected to the nest.",
            Self::Incompatible => "This client and the nest have no common protocol version.",
        }
    }
}

/// Main-pane load state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ShellStatus {
    /// The pane has data and can render normally.
    #[default]
    Ready,
    /// Data is being loaded.
    Loading {
        /// Human-readable progress message.
        message: String,
    },
    /// Loading failed.
    Error {
        /// Human-readable error message.
        message: String,
    },
}

impl ShellStatus {
    /// Builds a loading state.
    pub fn loading(message: impl Into<String>) -> Self {
        Self::Loading {
            message: message.into(),
        }
    }

    /// Builds an error state.
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }

    /// Whether the pane is loading.
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    /// Whether the pane shows an error.
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error { .. })
    }
}

/// Known v1 channel kinds.
///
/// The protocol treats `type` as an open string, so unknown values are
/// preserved and rendered as a generic channel instead of failing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    /// Text chat.
    Text,
    /// Voice chat.
    Voice,
    /// Video chat.
    Video,
    /// A kind this client version does not know.
    Unknown(String),
}

impl ChannelKind {
    /// Parses a channel `type` value from the protocol.
    pub fn parse(value: &str) -> Self {
        match value {
            "text" => Self::Text,
            "voice" => Self::Voice,
            "video" => Self::Video,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// The glyph drawn before the channel name.
    pub fn glyph(&self) -> &'static str {
        match self {
            Self::Text => "#",
            Self::Voice => "🔊",
            Self::Video => "▣",
            Self::Unknown(_) => "◇",
        }
    }

    /// Accessible description of the channel kind.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Text => "Text channel",
            Self::Voice => "Voice channel",
            Self::Video => "Video channel",
            Self::Unknown(_) => "Channel",
        }
    }

    /// Whether this is an unknown protocol kind.
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown(_))
    }
}

/// A channel shown in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelEntry {
    /// Channel ID with the `chn_` prefix. Empty for local-only fixtures.
    pub id: String,
    /// Owning room ID. Empty for local-only fixtures.
    pub room_id: String,
    /// Display name without a leading glyph.
    pub name: String,
    /// Channel kind.
    pub kind: ChannelKind,
    /// Optional topic shown in the main-pane header.
    pub topic: Option<String>,
    /// Advisory unread message count shown beside the channel.
    pub unread: u32,
}

impl ChannelEntry {
    /// Builds a channel of any kind.
    pub fn new(name: impl Into<String>, kind: ChannelKind) -> Self {
        Self {
            id: String::new(),
            room_id: String::new(),
            name: name.into(),
            kind,
            topic: None,
            unread: 0,
        }
    }

    /// Builds a text channel.
    pub fn text(name: impl Into<String>) -> Self {
        Self::new(name, ChannelKind::Text)
    }

    /// Sets the protocol channel and room IDs.
    pub fn with_ids(mut self, id: impl Into<String>, room_id: impl Into<String>) -> Self {
        self.id = id.into();
        self.room_id = room_id.into();
        self
    }

    /// Sets the optional topic.
    pub fn with_topic(mut self, topic: impl Into<String>) -> Self {
        self.topic = Some(topic.into());
        self
    }

    /// Sets the advisory unread count.
    pub fn with_unread(mut self, unread: u32) -> Self {
        self.unread = unread;
        self
    }
}

/// A group of channels inside a nest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomEntry {
    /// Room ID with the `rm_` prefix. Empty for local-only fixtures.
    pub id: String,
    /// Display name of the group.
    pub name: String,
    /// Channels in display order.
    pub channels: Vec<ChannelEntry>,
}

impl RoomEntry {
    /// Builds an empty room.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            channels: Vec::new(),
        }
    }

    /// Builds a room with channels.
    pub fn with_channels(name: impl Into<String>, channels: Vec<ChannelEntry>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            channels,
        }
    }

    /// Sets the protocol room ID.
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    /// Number of channels in this room.
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }
}

/// A nest shown in the left rail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestEntry {
    /// Nest ID with the `nst_` prefix. Empty for local-only fixtures.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Rooms in display order.
    pub rooms: Vec<RoomEntry>,
}

impl NestEntry {
    /// Builds a nest with no rooms.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            rooms: Vec::new(),
        }
    }

    /// Builds a nest with rooms.
    pub fn with_rooms(name: impl Into<String>, rooms: Vec<RoomEntry>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            rooms,
        }
    }

    /// Sets the protocol nest ID.
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    /// Every channel in the nest, flattened in display order.
    pub fn channels(&self) -> impl Iterator<Item = &ChannelEntry> {
        self.rooms.iter().flat_map(|room| room.channels.iter())
    }

    /// Number of channels in the nest.
    pub fn channel_count(&self) -> usize {
        self.channels().count()
    }
}

/// Widths and panel visibility computed from the window width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellLayout {
    /// Width of the nest rail in logical pixels.
    pub rail_width: f32,
    /// Width of the channel sidebar in logical pixels.
    pub sidebar_width: f32,
    /// Width of the member column in logical pixels.
    pub members_width: f32,
    /// Whether there is room for the member column.
    pub members_available: bool,
    /// Whether the window is in the compact breakpoint.
    pub compact: bool,
}

impl ShellLayout {
    /// Resolves the layout for a window width.
    ///
    /// The thresholds leave the content pane at least 380 px wide at the
    /// application's 640 px minimum window size.
    pub fn for_width(width: f32) -> Self {
        if width < 720.0 {
            Self {
                rail_width: 56.0,
                sidebar_width: 190.0,
                members_width: 200.0,
                members_available: false,
                compact: true,
            }
        } else if width < 900.0 {
            Self {
                rail_width: 64.0,
                sidebar_width: 220.0,
                members_width: 200.0,
                members_available: false,
                compact: true,
            }
        } else {
            Self {
                rail_width: 72.0,
                sidebar_width: 240.0,
                members_width: 220.0,
                members_available: true,
                compact: false,
            }
        }
    }
}

/// Selection and status for the community shell.
#[derive(Clone, Debug, PartialEq)]
pub struct ShellState {
    profile: SessionProfile,
    nests: Vec<NestEntry>,
    selected_nest: usize,
    selected_channel: Option<usize>,
    members_open: bool,
    status: ShellStatus,
    connection: ConnectionState,
}

impl ShellState {
    /// Builds a shell with the signed-in nest and no loaded channels yet.
    pub fn from_profile(profile: SessionProfile, connection: ConnectionState) -> Self {
        let nests = vec![NestEntry::named(profile.nest.clone())];
        Self::with_nests(profile, nests, connection)
    }

    /// Builds a shell with explicit nests, selecting the first channel.
    pub fn with_nests(
        profile: SessionProfile,
        nests: Vec<NestEntry>,
        connection: ConnectionState,
    ) -> Self {
        let selected_channel = nests
            .first()
            .and_then(|nest| (nest.channel_count() > 0).then_some(0));
        Self {
            profile,
            nests,
            selected_nest: 0,
            selected_channel,
            members_open: true,
            status: ShellStatus::Ready,
            connection,
        }
    }

    /// The signed-in session summary.
    pub fn profile(&self) -> &SessionProfile {
        &self.profile
    }

    /// Nests in the rail.
    pub fn nests(&self) -> &[NestEntry] {
        &self.nests
    }

    /// Index of the selected nest.
    pub fn selected_nest_index(&self) -> usize {
        self.selected_nest
    }

    /// Index of the selected channel inside the selected nest.
    pub fn selected_channel_index(&self) -> Option<usize> {
        self.selected_channel
    }

    /// The selected nest, if any.
    pub fn selected_nest(&self) -> Option<&NestEntry> {
        self.nests.get(self.selected_nest)
    }

    /// The selected room and channel, if one is selected.
    pub fn selected_room_and_channel(&self) -> Option<(&RoomEntry, &ChannelEntry)> {
        let nest = self.selected_nest()?;
        let index = self.selected_channel?;
        nest.rooms
            .iter()
            .flat_map(|room| room.channels.iter().map(move |channel| (room, channel)))
            .nth(index)
    }

    /// The selected channel, if one is selected.
    pub fn selected_channel(&self) -> Option<&ChannelEntry> {
        self.selected_room_and_channel().map(|(_, channel)| channel)
    }

    /// Number of channels in the selected nest.
    pub fn selected_nest_channel_count(&self) -> usize {
        self.selected_nest()
            .map(NestEntry::channel_count)
            .unwrap_or(0)
    }

    /// Whether the member column is open.
    pub fn members_open(&self) -> bool {
        self.members_open
    }

    /// Whether the member column fits and is open.
    pub fn members_visible(&self, layout: ShellLayout) -> bool {
        self.members_open && layout.members_available
    }

    /// Current main-pane status.
    pub fn status(&self) -> &ShellStatus {
        &self.status
    }

    /// Current connection state.
    pub fn connection(&self) -> ConnectionState {
        self.connection
    }

    /// Selects a nest by index.
    ///
    /// Changing nests selects the first channel of the new nest, or clears the
    /// channel when the nest has none.
    pub fn select_nest(&mut self, index: usize) -> bool {
        if index >= self.nests.len() || index == self.selected_nest {
            return false;
        }
        self.selected_nest = index;
        self.selected_channel = (self.nests[index].channel_count() > 0).then_some(0);
        true
    }

    /// Selects a channel by its index in the flattened channel list.
    pub fn select_channel(&mut self, index: usize) -> bool {
        if index >= self.selected_nest_channel_count() || self.selected_channel == Some(index) {
            return false;
        }
        self.selected_channel = Some(index);
        true
    }

    /// Moves to the next nest, wrapping around.
    pub fn next_nest(&mut self) -> bool {
        if self.nests.len() < 2 {
            return false;
        }
        let next = (self.selected_nest + 1) % self.nests.len();
        self.select_nest(next)
    }

    /// Moves to the previous nest, wrapping around.
    pub fn previous_nest(&mut self) -> bool {
        if self.nests.len() < 2 {
            return false;
        }
        let previous = self
            .selected_nest
            .checked_sub(1)
            .unwrap_or(self.nests.len() - 1);
        self.select_nest(previous)
    }

    /// Moves to the next channel, wrapping around.
    pub fn next_channel(&mut self) -> bool {
        let count = self.selected_nest_channel_count();
        if count == 0 {
            return false;
        }
        let next = match self.selected_channel {
            Some(index) => (index + 1) % count,
            None => 0,
        };
        self.select_channel(next)
    }

    /// Moves to the previous channel, wrapping around.
    pub fn previous_channel(&mut self) -> bool {
        let count = self.selected_nest_channel_count();
        if count == 0 {
            return false;
        }
        let previous = match self.selected_channel {
            Some(0) | None => count - 1,
            Some(index) => index - 1,
        };
        self.select_channel(previous)
    }

    /// Toggles the member column preference.
    ///
    /// Returns the new preference. The column still requires a wide window.
    pub fn toggle_members(&mut self) -> bool {
        self.members_open = !self.members_open;
        self.members_open
    }

    /// Opens the member column if it was hidden.
    ///
    /// Returns whether the preference changed. The column still requires a wide
    /// window.
    pub fn show_members(&mut self) -> bool {
        if self.members_open {
            return false;
        }
        self.members_open = true;
        true
    }

    /// Replaces the nest list, clamping the selection to valid indexes.
    pub fn set_nests(&mut self, nests: Vec<NestEntry>) -> bool {
        if self.nests == nests {
            return false;
        }
        self.nests = nests;
        self.selected_nest = self.selected_nest.min(self.nests.len().saturating_sub(1));
        let count = self.selected_nest_channel_count();
        self.selected_channel = match self.selected_channel {
            _ if count == 0 => None,
            Some(index) if index < count => Some(index),
            _ => Some(0),
        };
        true
    }

    /// Sets one channel's advisory unread count.
    pub fn set_channel_unread(&mut self, channel_id: &str, unread: u32) -> bool {
        let mut changed = false;
        for nest in &mut self.nests {
            for room in &mut nest.rooms {
                for channel in &mut room.channels {
                    if channel.id == channel_id && channel.unread != unread {
                        channel.unread = unread;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Sums advisory unread counts across every visible channel.
    pub fn total_unread(&self) -> u32 {
        self.nests
            .iter()
            .flat_map(|nest| &nest.rooms)
            .flat_map(|room| &room.channels)
            .map(|channel| channel.unread)
            .fold(0u32, u32::saturating_add)
    }

    /// The window title with the total unread badge.
    pub fn unread_title(&self) -> String {
        let total = self.total_unread();
        if total == 0 {
            "Huginn".to_owned()
        } else {
            format!("Huginn ({total})")
        }
    }

    /// Replaces the main-pane status.
    pub fn set_status(&mut self, status: ShellStatus) -> bool {
        if self.status == status {
            return false;
        }
        self.status = status;
        true
    }

    /// Replaces the connection state.
    pub fn set_connection(&mut self, connection: ConnectionState) -> bool {
        if self.connection == connection {
            return false;
        }
        self.connection = connection;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> SessionProfile {
        SessionProfile::new("Ada", "Nest One", "REST v1 · gateway 1")
    }

    fn nest(name: &str, channels: &[&str]) -> NestEntry {
        let channels = channels
            .iter()
            .map(|name| ChannelEntry::text(*name))
            .collect();
        NestEntry::with_rooms(name, vec![RoomEntry::with_channels("General", channels)])
    }

    fn state() -> ShellState {
        ShellState::with_nests(
            profile(),
            vec![
                nest("Nest One", &["general", "random"]),
                nest("Nest Two", &[]),
            ],
            ConnectionState::Offline,
        )
    }

    #[test]
    fn from_profile_starts_with_one_empty_nest_and_no_channel() {
        let state = ShellState::from_profile(profile(), ConnectionState::Connecting);
        assert_eq!(state.nests().len(), 1);
        assert_eq!(state.nests()[0].name, "Nest One");
        assert_eq!(state.selected_nest_index(), 0);
        assert_eq!(state.selected_channel_index(), None);
        assert_eq!(state.connection(), ConnectionState::Connecting);
        assert_eq!(state.status(), &ShellStatus::Ready);
    }

    #[test]
    fn with_nests_selects_the_first_channel() {
        let state = state();
        assert_eq!(state.selected_nest_index(), 0);
        assert_eq!(state.selected_channel_index(), Some(0));
        assert_eq!(
            state
                .selected_channel()
                .map(|channel| channel.name.as_str()),
            Some("general")
        );
    }

    #[test]
    fn select_nest_rejects_invalid_indexes_and_ignores_the_current_one() {
        let mut state = state();
        assert!(!state.select_nest(9));
        assert!(!state.select_nest(0));
        assert!(state.select_nest(1));
        assert_eq!(state.selected_nest_index(), 1);
        assert_eq!(state.selected_channel_index(), None);
    }

    #[test]
    fn select_channel_uses_the_flattened_order_within_one_nest() {
        let mut state = state();
        assert!(state.select_channel(1));
        assert_eq!(
            state
                .selected_channel()
                .map(|channel| channel.name.as_str()),
            Some("random")
        );
        assert!(!state.select_channel(1));
        assert!(!state.select_channel(5));
        assert!(state.select_nest(1));
        assert_eq!(state.selected_channel_index(), None);
        assert!(!state.select_channel(0));
    }

    #[test]
    fn next_and_previous_nest_wrap_and_reset_the_channel() {
        let mut state = state();
        assert!(state.next_nest());
        assert_eq!(state.selected_nest_index(), 1);
        assert_eq!(state.selected_channel_index(), None);
        assert!(state.next_nest());
        assert_eq!(state.selected_nest_index(), 0);
        assert_eq!(state.selected_channel_index(), Some(0));
        assert!(state.previous_nest());
        assert_eq!(state.selected_nest_index(), 1);
    }

    #[test]
    fn single_nest_navigation_is_a_no_op() {
        let mut state = ShellState::from_profile(profile(), ConnectionState::Offline);
        assert!(!state.next_nest());
        assert!(!state.previous_nest());
        assert!(!state.next_channel());
        assert!(!state.previous_channel());
        assert_eq!(state.selected_nest_index(), 0);
    }

    #[test]
    fn channel_navigation_wraps_in_both_directions() {
        let mut state = state();
        assert!(state.next_channel());
        assert_eq!(state.selected_channel_index(), Some(1));
        assert!(state.next_channel());
        assert_eq!(state.selected_channel_index(), Some(0));
        assert!(state.previous_channel());
        assert_eq!(state.selected_channel_index(), Some(1));
    }

    #[test]
    fn channels_from_every_room_are_addressable() {
        let mut state = ShellState::with_nests(
            profile(),
            vec![NestEntry::with_rooms(
                "Nest One",
                vec![
                    RoomEntry::with_channels("First", vec![ChannelEntry::text("one")]),
                    RoomEntry::with_channels(
                        "Second",
                        vec![ChannelEntry::text("two"), ChannelEntry::text("three")],
                    ),
                ],
            )],
            ConnectionState::Online,
        );
        assert_eq!(state.selected_nest_channel_count(), 3);
        assert!(state.select_channel(2));
        let (room, channel) = state.selected_room_and_channel().expect("room and channel");
        assert_eq!(room.name, "Second");
        assert_eq!(channel.name, "three");
    }

    #[test]
    fn members_require_both_the_preference_and_room() {
        let mut state = state();
        let compact = ShellLayout::for_width(800.0);
        let wide = ShellLayout::for_width(1_200.0);
        assert!(!state.members_visible(compact));
        assert!(state.members_visible(wide));

        assert!(!state.toggle_members());
        assert!(!state.members_visible(wide));
        assert!(state.show_members());
        assert!(state.members_visible(wide));
        assert!(!state.show_members());
        assert!(!state.toggle_members());
        assert!(!state.members_visible(wide));
    }

    #[test]
    fn layout_breakpoints_shrink_the_rail_and_sidebar() {
        let narrow = ShellLayout::for_width(640.0);
        assert_eq!(narrow.rail_width, 56.0);
        assert_eq!(narrow.sidebar_width, 190.0);
        assert!(!narrow.members_available);
        assert!(narrow.compact);

        let medium = ShellLayout::for_width(800.0);
        assert_eq!(medium.rail_width, 64.0);
        assert_eq!(medium.sidebar_width, 220.0);
        assert!(!medium.members_available);
        assert!(medium.compact);

        let wide = ShellLayout::for_width(1_200.0);
        assert_eq!(wide.rail_width, 72.0);
        assert_eq!(wide.sidebar_width, 240.0);
        assert!(wide.members_available);
        assert!(!wide.compact);
    }

    #[test]
    fn layout_boundaries_are_stable() {
        assert_eq!(ShellLayout::for_width(719.9).rail_width, 56.0);
        assert_eq!(ShellLayout::for_width(720.0).rail_width, 64.0);
        assert_eq!(ShellLayout::for_width(899.9).rail_width, 64.0);
        assert_eq!(ShellLayout::for_width(900.0).rail_width, 72.0);
    }

    #[test]
    fn unknown_channel_kinds_are_preserved_not_rejected() {
        let kind = ChannelKind::parse("forum");
        assert!(kind.is_unknown());
        assert_eq!(kind.glyph(), "◇");
        assert_eq!(ChannelKind::parse("text").glyph(), "#");
        assert_eq!(ChannelKind::parse("voice").label(), "Voice channel");
        assert_eq!(ChannelKind::parse("video").label(), "Video channel");
    }

    #[test]
    fn status_and_connection_setters_report_changes() {
        let mut state = state();
        assert!(!state.set_connection(ConnectionState::Offline));
        assert!(state.set_connection(ConnectionState::Reconnecting));
        assert!(state.connection().is_banner_visible());
        assert!(state.set_status(ShellStatus::loading("Loading channels")));
        assert!(state.status().is_loading());
        assert!(state.set_status(ShellStatus::error("Nope")));
        assert!(state.status().is_error());
        assert!(!state.set_status(ShellStatus::error("Nope")));
        assert!(state.set_status(ShellStatus::Ready));
    }

    #[test]
    fn channel_unread_counts_update_by_protocol_id() {
        let mut state = ShellState::with_nests(
            profile(),
            vec![NestEntry::with_rooms(
                "Nest One",
                vec![RoomEntry::with_channels(
                    "General",
                    vec![
                        ChannelEntry::text("general").with_ids("chn_1", "rm_1"),
                        ChannelEntry::text("random").with_ids("chn_2", "rm_1"),
                    ],
                )],
            )],
            ConnectionState::Online,
        );
        assert!(state.set_channel_unread("chn_2", 3));
        assert_eq!(state.total_unread(), 3);
        assert_eq!(state.unread_title(), "Huginn (3)");
        assert_eq!(
            state
                .selected_nest()
                .expect("nest")
                .channels()
                .nth(1)
                .expect("channel")
                .unread,
            3
        );
        assert!(!state.set_channel_unread("chn_2", 3));
        assert!(!state.set_channel_unread("chn_missing", 9));
        assert!(state.set_channel_unread("chn_2", 0));
        assert_eq!(state.total_unread(), 0);
        assert_eq!(state.unread_title(), "Huginn");
        assert_eq!(
            state
                .selected_nest()
                .expect("nest")
                .channels()
                .nth(1)
                .expect("channel")
                .unread,
            0
        );
    }

    #[test]
    fn set_nests_clamps_the_selection_and_keeps_a_valid_channel() {
        let mut state = state();
        assert!(state.select_channel(1));
        let replacement = vec![nest("Only", &["general"])];
        assert!(state.set_nests(replacement));
        assert_eq!(state.selected_nest_index(), 0);
        assert_eq!(state.selected_channel_index(), Some(0));
        assert!(!state.set_nests(state.nests().to_vec()));
    }

    #[test]
    fn known_nests_match_origins_with_optional_trailing_slash() {
        let nest = KnownNest::new("https://nest.example/", "Nest");
        assert!(nest.same_origin("https://nest.example"));
        assert!(nest.same_origin("https://nest.example/"));
        assert!(!nest.same_origin("https://other.example/"));
        assert!(KnownNest::new("https://nest.example", "Nest").same_origin(&nest.url));
    }

    #[test]
    fn online_connection_hides_the_banner() {
        for (connection, visible) in [
            (ConnectionState::Online, false),
            (ConnectionState::Connecting, true),
            (ConnectionState::Reconnecting, true),
            (ConnectionState::Offline, true),
            (ConnectionState::Incompatible, true),
        ] {
            assert_eq!(connection.is_banner_visible(), visible);
        }
        assert_eq!(ConnectionState::default(), ConnectionState::Offline);
        assert_eq!(
            ConnectionState::Incompatible.detail(),
            "This client and the nest have no common protocol version."
        );
    }
}
