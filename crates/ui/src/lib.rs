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

//! GPUI views, components, and theming for the Huginn client.
//!
//! This crate performs no network, database, audio, or media I/O. Views receive
//! already-resolved data and send intent back to the app through callbacks or
//! channels owned by the app crate.

pub mod chat;
pub mod components;
pub mod discovery;
pub mod members;
pub mod platform;
pub mod root;
pub mod settings;
pub mod shell;
pub mod theme;
pub mod video;
pub mod views;
pub mod voice;

pub use chat::{
    format_bytes, format_clock, is_https_url, new_nonce, split_links, ChatAttachment, ChatEmbed,
    ChatMessage, ChatMessageState, ChatReaction, ChatRow, ChatState, ChatStatus, GifItem,
    GifPickerState, GifStatus, GifTab, MessageSegment, PendingAttachment, UploadState,
};
pub use components::{
    avatar::{Avatar, AvatarSize},
    badge::{Badge, BadgeTone},
    button::{Button, ButtonVariant},
    channel_item::ChannelItem,
    connection_banner::ConnectionBanner,
    icon_button::IconButton,
    input::Input,
    text_input::{TextBuffer, TextInput},
    tooltip::Tooltip,
};
pub use discovery::{
    filter_values, DiscoveryResult, DiscoverySort, DiscoveryState, DiscoveryStatus, FlockEntry,
    FlockHealth,
};
pub use members::{MemberGroup, MemberProfile, MemberRow, MembersState, Presence, RoleInfo};
pub use root::RootView;
pub use settings::{
    default_shortcuts, AboutInfo, AccountInfo, DeviceChoice, SettingsModel, SettingsStatus,
    SettingsTab, SettingsValues, ShortcutInfo,
};
pub use shell::{
    ChannelEntry, ChannelKind, ConnectionState, KnownNest, NestEntry, RoomEntry, SessionProfile,
    ShellLayout, ShellState, ShellStatus,
};
pub use theme::{Theme, ThemeMode};
pub use video::{
    render_image, CameraChoice, ScreenChoice, VideoFocus, VideoModel, VideoStatus, VideoTile,
};
pub use views::onboarding::{OnboardingIntent, OnboardingPhase, OnboardingView};
pub use views::shell::{bind_shell_keys, ShellIntent, ShellView};
pub use voice::{VoiceModel, VoiceParticipant, VoiceSessionView, VoiceStatus, SPEAKING_TTL};
