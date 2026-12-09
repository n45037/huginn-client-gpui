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

//! Persisted settings and conversion to service configuration.
//!
//! Settings live in the existing SQLite `settings` table under one versioned
//! key. The config file and environment provide startup defaults; a persisted
//! record overrides them when it decodes and sanitizes successfully. Corrupt
//! records are ignored and logged without echoing their contents.

use huginn_store::{Store, StoreError};
use huginn_ui::SettingsValues;
use serde_json::Error as JsonError;
use thiserror::Error;
use tracing::warn;

use crate::config::{Config, GifConfig, VideoConfig, VoiceConfig};

/// The versioned settings key in the local `settings` table.
pub const SETTINGS_KEY: &str = "settings.v1";

/// Settings persistence failures.
#[derive(Debug, Error)]
pub enum SettingsError {
    /// The values could not be encoded.
    #[error("settings could not be encoded: {0}")]
    Encode(#[from] JsonError),
    /// The local store rejected the write.
    #[error("settings could not be saved: {0}")]
    Store(#[from] StoreError),
}

/// Builds settings from the startup config defaults.
pub fn from_config(config: &Config) -> SettingsValues {
    let mut values = SettingsValues {
        theme: config.theme_mode().unwrap_or_default(),
        desktop_notifications: config.notifications.desktop,
        input_device: config.voice.input_device.clone(),
        output_device: config.voice.output_device.clone(),
        self_mute: config.voice.self_mute,
        self_deaf: config.voice.self_deaf,
        camera_device: config.video.camera_device.clone(),
        screen_source: config.video.screen_source,
        video_width: config.video.width,
        video_height: config.video.height,
        video_fps: config.video.fps,
        camera_bitrate_bps: config.video.camera_bitrate_bps,
        screen_bitrate_bps: config.video.screen_bitrate_bps,
        start_camera: config.video.start_camera,
        start_screen: config.video.start_screen,
        gif_provider: config.gif.provider.clone(),
        gif_api_key: config.gif.api_key.clone(),
        gif_content_filter: config.gif.content_filter.clone(),
        gif_rating: config.gif.rating.clone(),
        gif_autoplay: config.gif.autoplay,
    };
    values.sanitize();
    values
}

/// Loads persisted settings over the config defaults.
///
/// A missing or corrupt record falls back to the config. Store failures are
/// logged and also fall back, so a damaged settings row cannot prevent startup.
pub fn load(store: &Store, config: &Config) -> SettingsValues {
    let mut values = from_config(config);
    match store.setting(SETTINGS_KEY) {
        Ok(Some(encoded)) => match serde_json::from_str::<SettingsValues>(&encoded) {
            Ok(mut persisted) => {
                persisted.sanitize();
                values = persisted;
            }
            Err(error) => warn!(%error, "stored settings could not be decoded; using config"),
        },
        Ok(None) => {}
        Err(error) => warn!(%error, "stored settings could not be read; using config"),
    }
    values
}

/// Sanitizes and persists settings, returning the canonical values.
pub fn save(store: &Store, values: &SettingsValues) -> Result<SettingsValues, SettingsError> {
    let mut values = values.clone();
    values.sanitize();
    let encoded = serde_json::to_string(&values)?;
    store.set_setting(SETTINGS_KEY, &encoded)?;
    Ok(values)
}

/// Builds the GIF provider configuration.
pub fn gif_config(values: &SettingsValues) -> GifConfig {
    GifConfig {
        provider: values.gif_provider.clone(),
        api_key: values.gif_api_key.clone(),
        content_filter: values.gif_content_filter.clone(),
        rating: values.gif_rating.clone(),
        autoplay: values.gif_autoplay,
    }
}

/// Builds the voice audio configuration.
pub fn voice_config(values: &SettingsValues) -> VoiceConfig {
    VoiceConfig {
        input_device: values.input_device.clone(),
        output_device: values.output_device.clone(),
        self_mute: values.self_mute,
        self_deaf: values.self_deaf,
    }
}

/// Builds the camera and screen capture configuration.
pub fn video_config(values: &SettingsValues) -> VideoConfig {
    VideoConfig {
        camera_device: values.camera_device.clone(),
        screen_source: values.screen_source,
        width: values.video_width,
        height: values.video_height,
        fps: values.video_fps,
        camera_bitrate_bps: values.camera_bitrate_bps,
        screen_bitrate_bps: values.screen_bitrate_bps,
        start_camera: values.start_camera,
        start_screen: values.start_screen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huginn_ui::ThemeMode;

    fn store() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().expect("temp");
        let store = Store::open(directory.path().join("cache.sqlite")).expect("store");
        (directory, store)
    }

    #[test]
    fn config_defaults_map_to_settings() {
        let config = Config::default();
        let values = from_config(&config);
        assert_eq!(values.theme, ThemeMode::Dark);
        assert!(values.desktop_notifications);
        assert_eq!(values.video_width, 1280);
        assert_eq!(values.gif_provider, "klipy");
    }

    #[test]
    fn settings_round_trip_through_the_store() {
        let (_directory, store) = store();
        let values = SettingsValues {
            theme: ThemeMode::Light,
            gif_provider: "giphy".to_owned(),
            gif_api_key: "test-key".to_owned(),
            video_width: 960,
            desktop_notifications: false,
            ..SettingsValues::default()
        };

        let saved = save(&store, &values).expect("save");
        let loaded = load(&store, &Config::default());
        assert_eq!(loaded, saved);
        assert_eq!(loaded.theme, ThemeMode::Light);
        assert_eq!(loaded.gif_api_key, "test-key");
    }

    #[test]
    fn persisted_values_override_the_config_file() {
        let (_directory, store) = store();
        let mut config = Config::default();
        config.ui.theme = "light".to_owned();
        config.gif.autoplay = false;
        let values = SettingsValues {
            theme: ThemeMode::Dark,
            gif_autoplay: true,
            ..SettingsValues::default()
        };
        save(&store, &values).expect("save");
        let loaded = load(&store, &config);
        assert_eq!(loaded.theme, ThemeMode::Dark);
        assert!(loaded.gif_autoplay);
    }

    #[test]
    fn corrupt_records_fall_back_to_config() {
        let (_directory, store) = store();
        store
            .set_setting(SETTINGS_KEY, "{not-json")
            .expect("corrupt row");
        let loaded = load(&store, &Config::default());
        assert_eq!(loaded, from_config(&Config::default()));
    }

    #[test]
    fn out_of_range_records_are_sanitized() {
        let (_directory, store) = store();
        let mut values = SettingsValues {
            video_width: 99_999,
            video_fps: 0,
            gif_provider: "tenor".to_owned(),
            ..SettingsValues::default()
        };
        values.video_height = 720;
        let saved = save(&store, &values).expect("save");
        assert_eq!(saved.video_width, 3840);
        assert_eq!(saved.video_fps, 1);
        assert_eq!(saved.gif_provider, "klipy");
    }

    #[test]
    fn service_configs_use_the_saved_values() {
        let values = SettingsValues {
            input_device: Some("mic-1".to_owned()),
            output_device: Some("speaker-1".to_owned()),
            camera_device: Some("camera-1".to_owned()),
            screen_source: Some(2),
            gif_provider: "giphy".to_owned(),
            gif_autoplay: false,
            self_mute: true,
            ..SettingsValues::default()
        };

        let voice = voice_config(&values);
        assert_eq!(voice.input_device.as_deref(), Some("mic-1"));
        assert!(voice.self_mute);
        let video = video_config(&values);
        assert_eq!(video.camera_device.as_deref(), Some("camera-1"));
        assert_eq!(video.screen_source, Some(2));
        let gif = gif_config(&values);
        assert_eq!(gif.provider, "giphy");
        assert!(!gif.autoplay);
    }
}
