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

//! Pure settings model.
//!
//! Values are local client preferences: appearance, audio/video devices,
//! notification policy, and the GIF provider. This module performs no I/O; the
//! app persists the values and applies them to services and workers.

use serde::{Deserialize, Serialize};

use crate::{
    theme::ThemeMode,
    video::{CameraChoice, ScreenChoice},
};

/// Settings tabs in display order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    /// Session profile and versions.
    #[default]
    Account,
    /// Microphone, speakers, and join defaults.
    Audio,
    /// Camera, screen, and capture defaults.
    Video,
    /// Rooms and channels on the current nest.
    Server,
    /// Color scheme.
    Appearance,
    /// Desktop notifications.
    Notifications,
    /// GIF provider key and attribution settings.
    Gif,
    /// Keyboard shortcuts.
    Shortcuts,
    /// Version, data directory, and crash log.
    About,
}

impl SettingsTab {
    /// Every tab in display order.
    pub const ALL: [Self; 9] = [
        Self::Account,
        Self::Audio,
        Self::Video,
        Self::Server,
        Self::Appearance,
        Self::Notifications,
        Self::Gif,
        Self::Shortcuts,
        Self::About,
    ];

    /// The tab label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::Server => "Server",
            Self::Appearance => "Appearance",
            Self::Notifications => "Notifications",
            Self::Gif => "GIF",
            Self::Shortcuts => "Shortcuts",
            Self::About => "About",
        }
    }

    /// The next tab, wrapping at the end.
    pub fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default();
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    /// The previous tab, wrapping at the start.
    pub fn previous(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default();
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// The zero-based tab index.
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default()
    }
}

/// One selectable audio device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceChoice {
    /// Stable cpal device ID.
    pub id: String,
    /// Human-readable name.
    pub name: String,
}

/// Settings values persisted by the app.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsValues {
    /// Color scheme.
    pub theme: ThemeMode,
    /// Show desktop notifications for inactive-channel messages.
    pub desktop_notifications: bool,
    /// Preferred microphone device ID.
    pub input_device: Option<String>,
    /// Preferred speaker device ID.
    pub output_device: Option<String>,
    /// Join voice muted.
    pub self_mute: bool,
    /// Join voice deafened.
    pub self_deaf: bool,
    /// Preferred camera device ID.
    pub camera_device: Option<String>,
    /// Preferred screen source ID.
    pub screen_source: Option<u32>,
    /// Capture width.
    pub video_width: u32,
    /// Capture height.
    pub video_height: u32,
    /// Capture frame rate.
    pub video_fps: u32,
    /// Camera VP8 bitrate.
    pub camera_bitrate_bps: u32,
    /// Screen VP8 bitrate.
    pub screen_bitrate_bps: u32,
    /// Start the camera with a new voice session.
    pub start_camera: bool,
    /// Start screen sharing with a new voice session.
    pub start_screen: bool,
    /// `klipy` or `giphy`.
    pub gif_provider: String,
    /// Provider app key. Not a user secret under ADR 0003.
    pub gif_api_key: String,
    /// Klipy content filter.
    pub gif_content_filter: String,
    /// Giphy rating.
    pub gif_rating: String,
    /// Load message GIFs automatically.
    pub gif_autoplay: bool,
}

impl Default for SettingsValues {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            desktop_notifications: true,
            input_device: None,
            output_device: None,
            self_mute: false,
            self_deaf: false,
            camera_device: None,
            screen_source: None,
            video_width: 1280,
            video_height: 720,
            video_fps: 30,
            camera_bitrate_bps: 1_500_000,
            screen_bitrate_bps: 2_500_000,
            start_camera: false,
            start_screen: false,
            gif_provider: "klipy".to_owned(),
            gif_api_key: String::new(),
            gif_content_filter: "medium".to_owned(),
            gif_rating: "pg-13".to_owned(),
            gif_autoplay: true,
        }
    }
}

impl std::fmt::Debug for SettingsValues {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SettingsValues")
            .field("theme", &self.theme)
            .field("desktop_notifications", &self.desktop_notifications)
            .field("input_device", &self.input_device)
            .field("output_device", &self.output_device)
            .field("self_mute", &self.self_mute)
            .field("self_deaf", &self.self_deaf)
            .field("camera_device", &self.camera_device)
            .field("screen_source", &self.screen_source)
            .field("video_width", &self.video_width)
            .field("video_height", &self.video_height)
            .field("video_fps", &self.video_fps)
            .field("camera_bitrate_bps", &self.camera_bitrate_bps)
            .field("screen_bitrate_bps", &self.screen_bitrate_bps)
            .field("start_camera", &self.start_camera)
            .field("start_screen", &self.start_screen)
            .field("gif_provider", &self.gif_provider)
            .field("gif_api_key", &"<redacted>")
            .field("gif_content_filter", &self.gif_content_filter)
            .field("gif_rating", &self.gif_rating)
            .field("gif_autoplay", &self.gif_autoplay)
            .finish()
    }
}

impl SettingsValues {
    /// Clamps and normalizes untrusted or stale settings.
    pub fn sanitize(&mut self) {
        self.input_device = clean_optional(self.input_device.take());
        self.output_device = clean_optional(self.output_device.take());
        self.camera_device = clean_optional(self.camera_device.take());
        self.video_width = self.video_width.clamp(16, 3840);
        self.video_height = self.video_height.clamp(16, 2160);
        self.video_fps = self.video_fps.clamp(1, 60);
        self.camera_bitrate_bps = self.camera_bitrate_bps.clamp(32_000, 20_000_000);
        self.screen_bitrate_bps = self.screen_bitrate_bps.clamp(32_000, 20_000_000);
        self.gif_provider = match self.gif_provider.trim().to_ascii_lowercase().as_str() {
            "giphy" => "giphy".to_owned(),
            _ => "klipy".to_owned(),
        };
        self.gif_api_key = self.gif_api_key.trim().chars().take(256).collect();
        self.gif_content_filter = match self.gif_content_filter.trim().to_ascii_lowercase().as_str()
        {
            "off" | "low" | "high" => self.gif_content_filter.trim().to_ascii_lowercase(),
            _ => "medium".to_owned(),
        };
        self.gif_rating = match self.gif_rating.trim().to_ascii_lowercase().as_str() {
            "y" | "g" | "pg" | "pg-13" | "r" => self.gif_rating.trim().to_ascii_lowercase(),
            _ => "pg-13".to_owned(),
        };
    }

    /// Whether any GIF-relevant value differs from another snapshot.
    pub fn gif_changed(&self, other: &Self) -> bool {
        self.gif_provider != other.gif_provider
            || self.gif_api_key != other.gif_api_key
            || self.gif_content_filter != other.gif_content_filter
            || self.gif_rating != other.gif_rating
            || self.gif_autoplay != other.gif_autoplay
    }
}

/// Read-only account information.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountInfo {
    /// Signed-in display name.
    pub display_name: String,
    /// Opaque nest user ID.
    pub user_id: String,
    /// Nest display name.
    pub nest_name: String,
    /// Human-readable negotiated versions.
    pub versions: String,
}

/// Read-only build and path information.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AboutInfo {
    /// Client version.
    pub version: String,
    /// Pinned protocol version.
    pub spec_version: String,
    /// Local data directory.
    pub data_dir: String,
    /// Crash log path.
    pub crash_log: String,
}

/// One shortcut catalog entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutInfo {
    /// Key combination.
    pub keys: String,
    /// What the combination does.
    pub action: String,
}

/// Settings operation state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SettingsStatus {
    /// No operation has run.
    #[default]
    Idle,
    /// A save is in flight.
    Saving,
    /// The last save succeeded.
    Saved,
    /// The last operation failed.
    Error {
        /// User-presentable error text.
        message: String,
    },
}

/// Settings pane state.
#[derive(Clone, Debug)]
pub struct SettingsModel {
    open: bool,
    tab: SettingsTab,
    values: SettingsValues,
    saved: SettingsValues,
    status: SettingsStatus,
    input_devices: Vec<DeviceChoice>,
    output_devices: Vec<DeviceChoice>,
    cameras: Vec<CameraChoice>,
    screens: Vec<ScreenChoice>,
    account: AccountInfo,
    about: AboutInfo,
    shortcuts: Vec<ShortcutInfo>,
}

impl SettingsModel {
    /// Creates a closed settings pane from persisted values and session info.
    pub fn new(values: SettingsValues, account: AccountInfo, about: AboutInfo) -> Self {
        let mut values = values;
        values.sanitize();
        Self {
            open: false,
            tab: SettingsTab::Account,
            saved: values.clone(),
            values,
            status: SettingsStatus::Idle,
            input_devices: Vec::new(),
            output_devices: Vec::new(),
            cameras: Vec::new(),
            screens: Vec::new(),
            account,
            about,
            shortcuts: default_shortcuts(),
        }
    }

    /// Whether the pane is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the pane.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Closes the pane.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// The selected tab.
    pub fn tab(&self) -> SettingsTab {
        self.tab
    }

    /// Selects a tab.
    pub fn select_tab(&mut self, tab: SettingsTab) {
        self.tab = tab;
    }

    /// Selects the next tab.
    pub fn next_tab(&mut self) {
        self.tab = self.tab.next();
    }

    /// Selects the previous tab.
    pub fn previous_tab(&mut self) {
        self.tab = self.tab.previous();
    }

    /// Current values.
    pub fn values(&self) -> &SettingsValues {
        &self.values
    }

    /// Last persisted values.
    pub fn saved_values(&self) -> &SettingsValues {
        &self.saved
    }

    /// Whether there are unsaved edits.
    pub fn is_dirty(&self) -> bool {
        self.values != self.saved
    }

    /// The operation status.
    pub fn status(&self) -> &SettingsStatus {
        &self.status
    }

    /// Marks a save as in flight.
    pub fn mark_saving(&mut self) {
        self.status = SettingsStatus::Saving;
    }

    /// Applies a successful save.
    pub fn mark_saved(&mut self, mut values: SettingsValues) {
        values.sanitize();
        self.values = values.clone();
        self.saved = values;
        self.status = SettingsStatus::Saved;
    }

    /// Applies a failed save.
    pub fn mark_error(&mut self, message: impl Into<String>) {
        self.status = SettingsStatus::Error {
            message: message.into(),
        };
    }

    /// Reverts unsaved edits.
    pub fn reset(&mut self) {
        self.values = self.saved.clone();
        self.status = SettingsStatus::Idle;
    }

    /// Replaces the selectable audio devices.
    pub fn set_audio_devices(&mut self, inputs: Vec<DeviceChoice>, outputs: Vec<DeviceChoice>) {
        self.input_devices = inputs;
        self.output_devices = outputs;
    }

    /// The selectable microphones.
    pub fn input_devices(&self) -> &[DeviceChoice] {
        &self.input_devices
    }

    /// The selectable speakers.
    pub fn output_devices(&self) -> &[DeviceChoice] {
        &self.output_devices
    }

    /// Replaces the selectable cameras and screens.
    pub fn set_video_devices(&mut self, cameras: Vec<CameraChoice>, screens: Vec<ScreenChoice>) {
        self.cameras = cameras;
        self.screens = screens;
    }

    /// The selectable cameras.
    pub fn cameras(&self) -> &[CameraChoice] {
        &self.cameras
    }

    /// The selectable screens.
    pub fn screens(&self) -> &[ScreenChoice] {
        &self.screens
    }

    /// Replaces account information.
    pub fn set_account(&mut self, account: AccountInfo) {
        self.account = account;
    }

    /// Account information.
    pub fn account(&self) -> &AccountInfo {
        &self.account
    }

    /// Replaces build/path information.
    pub fn set_about(&mut self, about: AboutInfo) {
        self.about = about;
    }

    /// Build/path information.
    pub fn about(&self) -> &AboutInfo {
        &self.about
    }

    /// The shortcut catalog.
    pub fn shortcuts(&self) -> &[ShortcutInfo] {
        &self.shortcuts
    }

    /// Sets the theme.
    pub fn set_theme(&mut self, theme: ThemeMode) {
        self.values.theme = theme;
    }

    /// Sets the desktop notification toggle.
    pub fn set_desktop_notifications(&mut self, enabled: bool) {
        self.values.desktop_notifications = enabled;
    }

    /// Sets the microphone.
    pub fn set_input_device(&mut self, device: Option<String>) {
        self.values.input_device = clean_optional(device);
    }

    /// Sets the speaker.
    pub fn set_output_device(&mut self, device: Option<String>) {
        self.values.output_device = clean_optional(device);
    }

    /// Sets the join-muted default.
    pub fn set_self_mute(&mut self, muted: bool) {
        self.values.self_mute = muted;
    }

    /// Sets the join-deafened default.
    pub fn set_self_deaf(&mut self, deafened: bool) {
        self.values.self_deaf = deafened;
    }

    /// Sets the camera.
    pub fn set_camera_device(&mut self, device: Option<String>) {
        self.values.camera_device = clean_optional(device);
    }

    /// Sets the screen source.
    pub fn set_screen_source(&mut self, source: Option<u32>) {
        self.values.screen_source = source;
    }

    /// Adjusts the capture width by a step and clamps it.
    pub fn nudge_video_width(&mut self, delta: i32) {
        self.values.video_width = clamp_step(self.values.video_width, delta, 16, 3840, 160);
    }

    /// Adjusts the capture height by a step and clamps it.
    pub fn nudge_video_height(&mut self, delta: i32) {
        self.values.video_height = clamp_step(self.values.video_height, delta, 16, 2160, 90);
    }

    /// Adjusts the frame rate by a step and clamps it.
    pub fn nudge_video_fps(&mut self, delta: i32) {
        self.values.video_fps = clamp_step(self.values.video_fps, delta, 1, 60, 5);
    }

    /// Adjusts the camera bitrate by a step and clamps it.
    pub fn nudge_camera_bitrate(&mut self, delta: i32) {
        self.values.camera_bitrate_bps = clamp_step(
            self.values.camera_bitrate_bps,
            delta,
            32_000,
            20_000_000,
            250_000,
        );
    }

    /// Adjusts the screen bitrate by a step and clamps it.
    pub fn nudge_screen_bitrate(&mut self, delta: i32) {
        self.values.screen_bitrate_bps = clamp_step(
            self.values.screen_bitrate_bps,
            delta,
            32_000,
            20_000_000,
            250_000,
        );
    }

    /// Sets the auto-start camera default.
    pub fn set_start_camera(&mut self, enabled: bool) {
        self.values.start_camera = enabled;
    }

    /// Sets the auto-start screen default.
    pub fn set_start_screen(&mut self, enabled: bool) {
        self.values.start_screen = enabled;
    }

    /// Sets the GIF provider.
    pub fn set_gif_provider(&mut self, provider: &str) {
        self.values.gif_provider = provider.to_owned();
        self.values.sanitize();
    }

    /// Sets the GIF provider API key.
    pub fn set_gif_api_key(&mut self, key: impl Into<String>) {
        self.values.gif_api_key = key.into();
        self.values.sanitize();
    }

    /// Cycles the Klipy content filter.
    pub fn cycle_gif_content_filter(&mut self) {
        self.values.gif_content_filter = match self.values.gif_content_filter.as_str() {
            "off" => "low",
            "low" => "medium",
            "medium" => "high",
            _ => "off",
        }
        .to_owned();
    }

    /// Cycles the Giphy rating.
    pub fn cycle_gif_rating(&mut self) {
        self.values.gif_rating = match self.values.gif_rating.as_str() {
            "y" => "g",
            "g" => "pg",
            "pg" => "pg-13",
            "pg-13" => "r",
            _ => "y",
        }
        .to_owned();
    }

    /// Sets the GIF autoplay toggle.
    pub fn set_gif_autoplay(&mut self, enabled: bool) {
        self.values.gif_autoplay = enabled;
    }
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn clamp_step(value: u32, delta: i32, min: u32, max: u32, step: u32) -> u32 {
    let current = i64::from(value);
    let amount = i64::from(delta) * i64::from(step);
    (current + amount).clamp(i64::from(min), i64::from(max)) as u32
}

/// The shortcut catalog shown in Settings.
pub fn default_shortcuts() -> Vec<ShortcutInfo> {
    [
        ("Cmd/Ctrl + ,", "Open settings"),
        ("Esc", "Close settings or dismiss an overlay"),
        ("Alt + ↑ / ↓", "Previous or next channel"),
        ("Ctrl + Alt + ↑ / ↓", "Previous or next nest"),
        ("Ctrl/Cmd + Shift + M", "Toggle the member list"),
        ("Ctrl/Cmd + Shift + 1…8", "Jump to a settings tab"),
        ("Ctrl + Alt + ← / →", "Previous or next settings tab"),
        ("Ctrl/Cmd + S", "Save settings"),
        ("Ctrl/Cmd + Shift + R", "Reset unsaved settings"),
        ("Ctrl/Cmd + Shift + V", "Paste an image from the clipboard"),
        ("Enter", "Send the composer message"),
    ]
    .into_iter()
    .map(|(keys, action)| ShortcutInfo {
        keys: keys.to_owned(),
        action: action.to_owned(),
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> SettingsValues {
        SettingsValues::default()
    }

    fn model() -> SettingsModel {
        let mut values = values();
        values.theme = ThemeMode::Light;
        SettingsModel::new(
            values,
            AccountInfo {
                display_name: "Ada".to_owned(),
                user_id: "usr_1".to_owned(),
                nest_name: "Nest".to_owned(),
                versions: "REST v1".to_owned(),
            },
            AboutInfo {
                version: "0.1.0".to_owned(),
                spec_version: "1.0.0-rc.1".to_owned(),
                data_dir: "/tmp/huginn".to_owned(),
                crash_log: "/tmp/huginn/crash.log".to_owned(),
            },
        )
    }

    #[test]
    fn default_values_match_the_config_defaults() {
        let values = SettingsValues::default();
        assert_eq!(values.theme, ThemeMode::Dark);
        assert!(values.desktop_notifications);
        assert_eq!(values.video_width, 1280);
        assert_eq!(values.video_height, 720);
        assert_eq!(values.video_fps, 30);
        assert_eq!(values.gif_provider, "klipy");
        assert!(values.gif_autoplay);
    }

    #[test]
    fn values_round_trip_through_json() {
        let mut values = values();
        values.theme = ThemeMode::Light;
        values.gif_provider = "giphy".to_owned();
        values.gif_api_key = "test-key".to_owned();
        let json = serde_json::to_string(&values).expect("serialize");
        let decoded: SettingsValues = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, values);
    }

    #[test]
    fn sanitize_clamps_and_normalizes() {
        let mut values = SettingsValues {
            video_width: 99_999,
            video_height: 1,
            video_fps: 0,
            camera_bitrate_bps: 1,
            screen_bitrate_bps: 99_000_000,
            gif_provider: "TENOR".to_owned(),
            gif_content_filter: "high".to_owned(),
            gif_rating: "x".to_owned(),
            input_device: Some("  ".to_owned()),
            gif_api_key: "  key  ".to_owned(),
            ..values()
        };
        values.sanitize();
        assert_eq!(values.video_width, 3840);
        assert_eq!(values.video_height, 16);
        assert_eq!(values.video_fps, 1);
        assert_eq!(values.camera_bitrate_bps, 32_000);
        assert_eq!(values.screen_bitrate_bps, 20_000_000);
        assert_eq!(values.gif_provider, "klipy");
        assert_eq!(values.gif_content_filter, "high");
        assert_eq!(values.gif_rating, "pg-13");
        assert!(values.input_device.is_none());
        assert_eq!(values.gif_api_key, "key");
    }

    #[test]
    fn debug_redacts_the_provider_key() {
        let values = SettingsValues {
            gif_api_key: "super-secret-key".to_owned(),
            ..values()
        };
        let debug = format!("{values:?}");
        assert!(!debug.contains("super-secret-key"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn tabs_cycle_and_index() {
        assert_eq!(SettingsTab::Account.index(), 0);
        assert_eq!(SettingsTab::Account.previous(), SettingsTab::About);
        assert_eq!(SettingsTab::About.next(), SettingsTab::Account);
        assert_eq!(SettingsTab::Audio.next(), SettingsTab::Video);
    }

    #[test]
    fn dirty_tracking_and_reset() {
        let mut model = model();
        assert!(!model.is_dirty());
        model.set_theme(ThemeMode::Dark);
        assert!(model.is_dirty());
        model.reset();
        assert_eq!(model.values().theme, ThemeMode::Light);
        assert!(!model.is_dirty());
    }

    #[test]
    fn saving_updates_the_baseline() {
        let mut model = model();
        model.set_gif_provider("giphy");
        assert!(model.is_dirty());
        let mut saved = model.values().clone();
        saved.gif_provider = "giphy".to_owned();
        model.mark_saved(saved);
        assert!(!model.is_dirty());
        assert_eq!(model.values().gif_provider, "giphy");
        assert_eq!(model.status(), &SettingsStatus::Saved);
    }

    #[test]
    fn selection_and_steppers_are_clamped() {
        let mut model = model();
        model.set_input_device(Some("mic-1".to_owned()));
        assert_eq!(model.values().input_device.as_deref(), Some("mic-1"));
        model.set_input_device(Some("  ".to_owned()));
        assert!(model.values().input_device.is_none());
        model.nudge_video_width(100);
        assert_eq!(model.values().video_width, 3840);
        model.nudge_video_width(-100);
        assert_eq!(model.values().video_width, 16);
        model.nudge_video_fps(100);
        assert_eq!(model.values().video_fps, 60);
        model.nudge_camera_bitrate(-100);
        assert_eq!(model.values().camera_bitrate_bps, 32_000);
    }

    #[test]
    fn gif_cycles_cover_every_value() {
        let mut model = model();
        for expected in ["high", "off", "low", "medium"] {
            model.cycle_gif_content_filter();
            assert_eq!(model.values().gif_content_filter, expected);
        }
        for expected in ["r", "y", "g", "pg", "pg-13"] {
            model.cycle_gif_rating();
            assert_eq!(model.values().gif_rating, expected);
        }
    }

    #[test]
    fn shortcut_catalog_is_populated() {
        let model = model();
        assert!(!model.shortcuts().is_empty());
        assert!(model
            .shortcuts()
            .iter()
            .any(|shortcut| shortcut.keys.contains("Cmd/Ctrl + ,")));
    }
}
