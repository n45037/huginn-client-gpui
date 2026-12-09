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

//! TOML configuration with environment overrides.
//!
//! Precedence is: built-in defaults, then the TOML file, then environment
//! variables. Unknown TOML keys are ignored so newer files stay readable by an
//! older client. Environment variables are validated rather than silently
//! skipped: a typo in `HUGINN_THEME` should be visible at startup.

use std::{
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use huginn_ui::ThemeMode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Name of the per-user configuration file.
pub const CONFIG_FILE_NAME: &str = "config.toml";

/// Environment variable overriding the config file path.
pub const ENV_CONFIG: &str = "HUGINN_CONFIG";

/// Environment variable overriding the data directory.
pub const ENV_DATA_DIR: &str = "HUGINN_DATA_DIR";

/// Environment variable overriding `logging.filter`.
pub const ENV_LOG_FILTER: &str = "HUGINN_LOG_FILTER";

/// Environment variable overriding `ui.theme`.
pub const ENV_THEME: &str = "HUGINN_THEME";

/// Environment variable overriding `security.key_store`.
pub const ENV_KEY_STORE: &str = "HUGINN_KEY_STORE";

/// Environment variable overriding `discovery.flocks` with a comma-separated list.
pub const ENV_FLOCKS: &str = "HUGINN_FLOCKS";

/// Environment variable overriding `gif.provider`.
pub const ENV_GIF_PROVIDER: &str = "HUGINN_GIF_PROVIDER";

/// Environment variable overriding `gif.api_key`.
pub const ENV_GIF_API_KEY: &str = "HUGINN_GIF_API_KEY";

/// Environment variable overriding `gif.content_filter`.
pub const ENV_GIF_CONTENT_FILTER: &str = "HUGINN_GIF_CONTENT_FILTER";

/// Environment variable overriding `gif.rating`.
pub const ENV_GIF_RATING: &str = "HUGINN_GIF_RATING";

/// Environment variable overriding `gif.autoplay`.
pub const ENV_GIF_AUTOPLAY: &str = "HUGINN_GIF_AUTOPLAY";

/// Environment variable overriding `voice.input_device`.
pub const ENV_VOICE_INPUT: &str = "HUGINN_VOICE_INPUT";

/// Environment variable overriding `voice.output_device`.
pub const ENV_VOICE_OUTPUT: &str = "HUGINN_VOICE_OUTPUT";

/// Environment variable overriding `voice.self_mute`.
pub const ENV_VOICE_SELF_MUTE: &str = "HUGINN_VOICE_SELF_MUTE";

/// Environment variable overriding `voice.self_deaf`.
pub const ENV_VOICE_SELF_DEAF: &str = "HUGINN_VOICE_SELF_DEAF";

/// Environment variable overriding `video.camera_device`.
pub const ENV_VIDEO_CAMERA: &str = "HUGINN_VIDEO_CAMERA";

/// Environment variable overriding `video.screen_source`.
pub const ENV_VIDEO_SCREEN: &str = "HUGINN_VIDEO_SCREEN";

/// Environment variable overriding `video.width`.
pub const ENV_VIDEO_WIDTH: &str = "HUGINN_VIDEO_WIDTH";

/// Environment variable overriding `video.height`.
pub const ENV_VIDEO_HEIGHT: &str = "HUGINN_VIDEO_HEIGHT";

/// Environment variable overriding `video.fps`.
pub const ENV_VIDEO_FPS: &str = "HUGINN_VIDEO_FPS";

/// Environment variable overriding `video.camera_bitrate_bps`.
pub const ENV_VIDEO_CAMERA_BITRATE: &str = "HUGINN_VIDEO_CAMERA_BITRATE";

/// Environment variable overriding `video.screen_bitrate_bps`.
pub const ENV_VIDEO_SCREEN_BITRATE: &str = "HUGINN_VIDEO_SCREEN_BITRATE";

/// Environment variable overriding `video.start_camera`.
pub const ENV_VIDEO_START_CAMERA: &str = "HUGINN_VIDEO_START_CAMERA";

/// Environment variable overriding `video.start_screen`.
pub const ENV_VIDEO_START_SCREEN: &str = "HUGINN_VIDEO_START_SCREEN";

/// Environment variable overriding `notifications.desktop`.
pub const ENV_NOTIFICATIONS_DESKTOP: &str = "HUGINN_NOTIFICATIONS_DESKTOP";

/// Runtime configuration for the desktop client.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Diagnostic logging settings.
    pub logging: LoggingConfig,
    /// User-interface settings.
    pub ui: UiConfig,
    /// Secret-storage settings.
    pub security: SecurityConfig,
    /// Discovery settings.
    pub discovery: DiscoveryConfig,
    /// GIF provider settings.
    pub gif: GifConfig,
    /// Voice audio settings.
    pub voice: VoiceConfig,
    /// Camera and screen capture settings.
    pub video: VideoConfig,
    /// Desktop notification settings.
    pub notifications: NotificationsConfig,
}

/// Secret-storage configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    /// `keychain` (default) or `file`.
    pub key_store: String,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            key_store: KeyStoreMode::Keychain.as_str().to_owned(),
        }
    }
}

/// Voice capture and playback settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    /// Preferred input device ID; the system default is used when absent.
    pub input_device: Option<String>,
    /// Preferred output device ID; the system default is used when absent.
    pub output_device: Option<String>,
    /// Join voice channels with the microphone muted.
    pub self_mute: bool,
    /// Join voice channels with playback deafened.
    pub self_deaf: bool,
}

/// Camera and screen capture settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    /// Preferred camera device ID; the first camera is used when absent.
    pub camera_device: Option<String>,
    /// Preferred screen source ID; the primary screen is used when absent.
    pub screen_source: Option<u32>,
    /// Coded capture width.
    pub width: u32,
    /// Coded capture height.
    pub height: u32,
    /// Capture and encode frame rate.
    pub fps: u32,
    /// Camera VP8 bitrate ceiling.
    pub camera_bitrate_bps: u32,
    /// Screen-share VP8 bitrate ceiling.
    pub screen_bitrate_bps: u32,
    /// Start the camera automatically after joining a video-capable channel.
    pub start_camera: bool,
    /// Start screen sharing automatically after joining.
    pub start_screen: bool,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            camera_device: None,
            screen_source: None,
            width: 1280,
            height: 720,
            fps: 30,
            camera_bitrate_bps: 1_500_000,
            screen_bitrate_bps: 2_500_000,
            start_camera: false,
            start_screen: false,
        }
    }
}

/// Desktop notification preferences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationsConfig {
    /// Show native notifications for inactive-channel messages.
    pub desktop: bool,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self { desktop: true }
    }
}

/// The backend used for identity seeds and tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyStoreMode {
    /// The operating-system keychain.
    Keychain,
    /// The Argon2id + XChaCha20-Poly1305 vault file.
    File,
}

impl KeyStoreMode {
    /// Parses a configured backend name.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "keychain" => Some(Self::Keychain),
            "file" => Some(Self::File),
            _ => None,
        }
    }

    /// The configuration name for this mode.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keychain => "keychain",
            Self::File => "file",
        }
    }
}

/// Public discovery configuration.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscoveryConfig {
    /// Flock URLs searched for public nests, in display order.
    pub flocks: Vec<String>,
}

/// Client-side GIF provider configuration.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GifConfig {
    /// Provider name: `klipy` (default) or `giphy`.
    pub provider: String,
    /// App API key. Provider keys are app keys, not user secrets.
    pub api_key: String,
    /// Klipy content filter: `off`, `low`, `medium`, or `high`.
    pub content_filter: String,
    /// Giphy rating: `y`, `g`, `pg`, `pg-13`, or `r`.
    pub rating: String,
    /// Whether message GIFs load without an explicit click.
    pub autoplay: bool,
}

impl Default for GifConfig {
    fn default() -> Self {
        Self {
            provider: "klipy".to_owned(),
            api_key: String::new(),
            content_filter: "medium".to_owned(),
            rating: "pg-13".to_owned(),
            autoplay: true,
        }
    }
}

impl fmt::Debug for GifConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GifConfig")
            .field("provider", &self.provider)
            .field("api_key", &"<redacted>")
            .field("content_filter", &self.content_filter)
            .field("rating", &self.rating)
            .field("autoplay", &self.autoplay)
            .finish()
    }
}

/// Logging configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// A `tracing` environment filter, for example `info` or
    /// `huginn_gateway=debug,info`.
    pub filter: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            filter: "info".to_owned(),
        }
    }
}

/// UI configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// The color scheme name: `dark` or `light`.
    pub theme: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark.as_str().to_owned(),
        }
    }
}

impl Config {
    /// Reads a TOML file, or returns defaults when the file does not exist.
    pub fn load_from_file(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }

        let contents = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        toml::from_str(&contents).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
    }

    /// Applies `HUGINN_*` overrides from an environment snapshot.
    ///
    /// Taking the environment as an argument keeps the precedence rules
    /// testable without mutating process-global state.
    pub fn apply_env<I, K, V>(&mut self, vars: I) -> Result<(), ConfigError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        for (key, value) in vars {
            match key.as_ref() {
                ENV_LOG_FILTER => self.logging.filter = value.as_ref().to_owned(),
                ENV_THEME => self.ui.theme = value.as_ref().to_owned(),
                ENV_KEY_STORE => self.security.key_store = value.as_ref().to_owned(),
                ENV_FLOCKS => {
                    self.discovery.flocks = value
                        .as_ref()
                        .split(',')
                        .map(str::trim)
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                ENV_GIF_PROVIDER => self.gif.provider = value.as_ref().to_owned(),
                ENV_GIF_API_KEY => self.gif.api_key = value.as_ref().to_owned(),
                ENV_GIF_CONTENT_FILTER => self.gif.content_filter = value.as_ref().to_owned(),
                ENV_GIF_RATING => self.gif.rating = value.as_ref().to_owned(),
                ENV_GIF_AUTOPLAY => {
                    self.gif.autoplay = parse_bool(value.as_ref()).ok_or_else(|| {
                        ConfigError::InvalidGifAutoplay {
                            value: value.as_ref().to_owned(),
                        }
                    })?;
                }
                ENV_VOICE_INPUT => {
                    self.voice.input_device = non_empty(value.as_ref());
                }
                ENV_VOICE_OUTPUT => {
                    self.voice.output_device = non_empty(value.as_ref());
                }
                ENV_VOICE_SELF_MUTE => {
                    self.voice.self_mute = parse_bool(value.as_ref()).ok_or_else(|| {
                        ConfigError::InvalidVoiceFlag {
                            field: "self_mute",
                            value: value.as_ref().to_owned(),
                        }
                    })?;
                }
                ENV_VOICE_SELF_DEAF => {
                    self.voice.self_deaf = parse_bool(value.as_ref()).ok_or_else(|| {
                        ConfigError::InvalidVoiceFlag {
                            field: "self_deaf",
                            value: value.as_ref().to_owned(),
                        }
                    })?;
                }
                ENV_VIDEO_CAMERA => {
                    self.video.camera_device = non_empty(value.as_ref());
                }
                ENV_VIDEO_SCREEN => {
                    self.video.screen_source =
                        match non_empty(value.as_ref()) {
                            Some(value) => Some(value.parse::<u32>().map_err(|_| {
                                ConfigError::InvalidVideo {
                                    field: "screen_source",
                                    value: value.clone(),
                                }
                            })?),
                            None => None,
                        };
                }
                ENV_VIDEO_WIDTH => {
                    self.video.width = parse_u32("width", value.as_ref())?;
                }
                ENV_VIDEO_HEIGHT => {
                    self.video.height = parse_u32("height", value.as_ref())?;
                }
                ENV_VIDEO_FPS => {
                    self.video.fps = parse_u32("fps", value.as_ref())?;
                }
                ENV_VIDEO_CAMERA_BITRATE => {
                    self.video.camera_bitrate_bps =
                        parse_u32("camera_bitrate_bps", value.as_ref())?;
                }
                ENV_VIDEO_SCREEN_BITRATE => {
                    self.video.screen_bitrate_bps =
                        parse_u32("screen_bitrate_bps", value.as_ref())?;
                }
                ENV_VIDEO_START_CAMERA => {
                    self.video.start_camera =
                        parse_bool(value.as_ref()).ok_or_else(|| ConfigError::InvalidVideo {
                            field: "start_camera",
                            value: value.as_ref().to_owned(),
                        })?;
                }
                ENV_VIDEO_START_SCREEN => {
                    self.video.start_screen =
                        parse_bool(value.as_ref()).ok_or_else(|| ConfigError::InvalidVideo {
                            field: "start_screen",
                            value: value.as_ref().to_owned(),
                        })?;
                }
                ENV_NOTIFICATIONS_DESKTOP => {
                    self.notifications.desktop = parse_bool(value.as_ref()).ok_or_else(|| {
                        ConfigError::InvalidNotificationFlag {
                            value: value.as_ref().to_owned(),
                        }
                    })?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Resolves the configured theme name.
    pub fn theme_mode(&self) -> Result<ThemeMode, ConfigError> {
        ThemeMode::parse(&self.ui.theme).ok_or_else(|| ConfigError::InvalidTheme {
            value: self.ui.theme.clone(),
        })
    }

    /// Resolves the configured GIF provider.
    pub fn gif_provider(&self) -> Result<huginn_gif::GifProvider, ConfigError> {
        huginn_gif::GifProvider::parse(&self.gif.provider).ok_or_else(|| {
            ConfigError::InvalidGifProvider {
                value: self.gif.provider.clone(),
            }
        })
    }

    /// Resolves the configured secret-storage backend.
    pub fn key_store_mode(&self) -> Result<KeyStoreMode, ConfigError> {
        KeyStoreMode::parse(&self.security.key_store).ok_or_else(|| ConfigError::InvalidKeyStore {
            value: self.security.key_store.clone(),
        })
    }

    /// Validates, normalizes, and deduplicates configured flock URLs.
    pub fn flock_urls(&self) -> Result<Vec<url::Url>, ConfigError> {
        let mut urls = Vec::new();
        for value in &self.discovery.flocks {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                continue;
            }
            let url = huginn_api::parse_flock_url(trimmed).map_err(|error| {
                ConfigError::InvalidFlockUrl {
                    value: value.clone(),
                    reason: error.to_string(),
                }
            })?;
            let normalized = url.as_str().trim_end_matches('/').to_owned();
            if !urls
                .iter()
                .any(|existing: &url::Url| existing.as_str().trim_end_matches('/') == normalized)
            {
                urls.push(url);
            }
        }
        Ok(urls)
    }
}

/// Fully resolved startup paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimePaths {
    /// The TOML config file.
    pub config_file: PathBuf,
    /// Directory for local data such as the crash log.
    pub data_dir: PathBuf,
}

impl RuntimePaths {
    /// Builds explicit paths. Used by tests and by the env-override path.
    pub fn new(config_file: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            config_file,
            data_dir,
        }
    }

    /// The encrypted fallback vault file under the data directory.
    pub fn vault_file(&self) -> PathBuf {
        self.data_dir.join("vault.huginn")
    }

    /// Resolves platform paths and applies `HUGINN_CONFIG`/`HUGINN_DATA_DIR`.
    pub fn discover() -> Result<Self, ConfigError> {
        Self::discover_with(std::env::var_os(ENV_CONFIG), std::env::var_os(ENV_DATA_DIR))
    }

    /// Resolves platform paths with explicit overrides.
    pub fn discover_with(
        config_override: Option<OsString>,
        data_override: Option<OsString>,
    ) -> Result<Self, ConfigError> {
        let project_dirs = ProjectDirs::from("network", "huginn", "Huginn")
            .ok_or(ConfigError::NoPlatformDirectories)?;

        let config_file = match config_override {
            Some(path) => PathBuf::from(path),
            None => project_dirs.config_dir().join(CONFIG_FILE_NAME),
        };
        let data_dir = match data_override {
            Some(path) => PathBuf::from(path),
            None => project_dirs.data_dir().to_path_buf(),
        };

        Ok(Self::new(config_file, data_dir))
    }
}

/// Configuration and paths resolved at startup.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedConfig {
    /// The effective configuration.
    pub config: Config,
    /// The paths used to load it.
    pub paths: RuntimePaths,
}

impl LoadedConfig {
    /// Loads platform defaults, the config file, and environment overrides.
    pub fn load() -> Result<Self, ConfigError> {
        let paths = RuntimePaths::discover()?;
        let mut config = Config::load_from_file(&paths.config_file)?;
        config.apply_env(std::env::vars_os().filter_map(|(key, value)| {
            Some((key.into_string().ok()?, value.into_string().ok()?))
        }))?;

        Ok(Self { config, paths })
    }
}

fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_u32(field: &'static str, value: &str) -> Result<u32, ConfigError> {
    value
        .trim()
        .parse::<u32>()
        .map_err(|_| ConfigError::InvalidVideo {
            field,
            value: value.to_owned(),
        })
}

/// Configuration errors surfaced at startup.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The platform has no usable config/data directories.
    #[error("no platform directories are available for configuration")]
    NoPlatformDirectories,

    /// The config file exists but could not be read.
    #[error("failed to read config file {path}: {source}")]
    Read {
        /// The config file.
        path: PathBuf,
        /// The underlying I/O error.
        source: std::io::Error,
    },

    /// The config file is not valid TOML or has the wrong shape.
    ///
    /// The TOML error is boxed because it is large on Windows and otherwise
    /// makes every `Result<_, ConfigError>` exceed the clippy size lint.
    #[error("failed to parse config file {path}: {source}")]
    Parse {
        /// The config file.
        path: PathBuf,
        /// The TOML error.
        source: Box<toml::de::Error>,
    },

    /// The configured theme name is unknown.
    #[error("unknown theme {value:?}; expected \"dark\" or \"light\"")]
    InvalidTheme {
        /// The rejected value.
        value: String,
    },

    /// The configured key-store backend is unknown.
    #[error("unknown key store {value:?}; expected \"keychain\" or \"file\"")]
    InvalidKeyStore {
        /// The rejected value.
        value: String,
    },

    /// A configured flock URL is invalid.
    #[error("invalid flock URL {value:?}: {reason}")]
    InvalidFlockUrl {
        /// The rejected value.
        value: String,
        /// Why it was rejected.
        reason: String,
    },

    /// The configured GIF provider is unknown.
    #[error("unknown GIF provider {value:?}; expected \"klipy\" or \"giphy\"")]
    InvalidGifProvider {
        /// The rejected value.
        value: String,
    },

    /// The configured GIF autoplay value is not a boolean.
    #[error("invalid GIF autoplay value {value:?}; expected true or false")]
    InvalidGifAutoplay {
        /// The rejected value.
        value: String,
    },

    /// A configured voice flag is not a boolean.
    #[error("invalid voice.{field} value {value:?}; expected true or false")]
    InvalidVoiceFlag {
        /// The rejected field.
        field: &'static str,
        /// The rejected value.
        value: String,
    },

    /// A configured video value is not valid.
    #[error("invalid video.{field} value {value:?}")]
    InvalidVideo {
        /// The rejected field.
        field: &'static str,
        /// The rejected value.
        value: String,
    },

    /// The configured desktop notification flag is not a boolean.
    #[error("invalid notifications.desktop value {value:?}; expected true or false")]
    InvalidNotificationFlag {
        /// The rejected value.
        value: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_config(contents: &str) -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join(CONFIG_FILE_NAME);
        let mut file = std::fs::File::create(&path).expect("config file");
        file.write_all(contents.as_bytes()).expect("write config");
        (directory, path)
    }

    #[test]
    fn missing_file_yields_defaults() {
        let directory = tempfile::tempdir().expect("temp dir");
        let config =
            Config::load_from_file(&directory.path().join("absent.toml")).expect("defaults");
        assert_eq!(config, Config::default());
        assert_eq!(config.logging.filter, "info");
        assert_eq!(config.theme_mode().expect("default theme"), ThemeMode::Dark);
    }

    #[test]
    fn toml_file_overrides_defaults_and_ignores_unknown_keys() {
        let (_directory, path) = write_config(
            r#"
future_key = true

[logging]
filter = "huginn_gateway=debug,info"

[ui]
theme = "light"
future_ui_key = "ignored"
"#,
        );

        let config = Config::load_from_file(&path).expect("parse config");
        assert_eq!(config.logging.filter, "huginn_gateway=debug,info");
        assert_eq!(config.ui.theme, "light");
        assert_eq!(config.theme_mode().expect("file theme"), ThemeMode::Light);
    }

    #[test]
    fn malformed_toml_is_reported_with_the_path() {
        let (_directory, path) = write_config("[ui\ntheme =");
        let error = Config::load_from_file(&path).expect_err("must fail");
        match error {
            ConfigError::Parse { path: reported, .. } => assert_eq!(reported, path),
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn environment_overrides_win_over_the_file() {
        let mut config = Config {
            logging: LoggingConfig {
                filter: "warn".to_owned(),
            },
            ui: UiConfig {
                theme: "light".to_owned(),
            },
            security: SecurityConfig {
                key_store: KeyStoreMode::File.as_str().to_owned(),
            },
            discovery: DiscoveryConfig::default(),
            gif: GifConfig::default(),
            voice: VoiceConfig::default(),
            video: VideoConfig::default(),
            notifications: NotificationsConfig::default(),
        };
        config
            .apply_env([
                (ENV_LOG_FILTER, "debug"),
                (ENV_THEME, "dark"),
                (ENV_KEY_STORE, "keychain"),
                (
                    ENV_FLOCKS,
                    "https://flock.example.test, https://flock2.example.test",
                ),
                (ENV_GIF_PROVIDER, "giphy"),
                (ENV_GIF_API_KEY, "test-key"),
                (ENV_GIF_CONTENT_FILTER, "high"),
                (ENV_GIF_RATING, "pg"),
                (ENV_GIF_AUTOPLAY, "false"),
                (ENV_VOICE_INPUT, "mic-1"),
                (ENV_VOICE_OUTPUT, "speaker-1"),
                (ENV_VOICE_SELF_MUTE, "true"),
                (ENV_VOICE_SELF_DEAF, "false"),
                (ENV_VIDEO_CAMERA, "camera-1"),
                (ENV_VIDEO_SCREEN, "2"),
                (ENV_VIDEO_WIDTH, "960"),
                (ENV_VIDEO_HEIGHT, "540"),
                (ENV_VIDEO_FPS, "24"),
                (ENV_VIDEO_CAMERA_BITRATE, "800000"),
                (ENV_VIDEO_SCREEN_BITRATE, "1200000"),
                (ENV_VIDEO_START_CAMERA, "true"),
                (ENV_VIDEO_START_SCREEN, "no"),
                (ENV_NOTIFICATIONS_DESKTOP, "false"),
                ("HUGINN_UNRELATED", "ignored"),
            ])
            .expect("apply env");

        assert_eq!(config.logging.filter, "debug");
        assert_eq!(config.theme_mode().expect("env theme"), ThemeMode::Dark);
        assert_eq!(
            config.key_store_mode().expect("env key store"),
            KeyStoreMode::Keychain
        );
        assert_eq!(
            config.discovery.flocks,
            vec![
                "https://flock.example.test".to_owned(),
                "https://flock2.example.test".to_owned()
            ]
        );
        assert_eq!(
            config.gif_provider().expect("env provider"),
            huginn_gif::GifProvider::Giphy
        );
        assert_eq!(config.gif.api_key, "test-key");
        assert_eq!(config.gif.content_filter, "high");
        assert_eq!(config.gif.rating, "pg");
        assert!(!config.gif.autoplay);
        assert_eq!(config.voice.input_device.as_deref(), Some("mic-1"));
        assert_eq!(config.voice.output_device.as_deref(), Some("speaker-1"));
        assert!(config.voice.self_mute);
        assert!(!config.voice.self_deaf);
        assert_eq!(config.video.camera_device.as_deref(), Some("camera-1"));
        assert_eq!(config.video.screen_source, Some(2));
        assert_eq!(config.video.width, 960);
        assert_eq!(config.video.height, 540);
        assert_eq!(config.video.fps, 24);
        assert_eq!(config.video.camera_bitrate_bps, 800_000);
        assert_eq!(config.video.screen_bitrate_bps, 1_200_000);
        assert!(config.video.start_camera);
        assert!(!config.video.start_screen);
        assert!(!config.notifications.desktop);
    }

    #[test]
    fn gif_defaults_and_validation_are_stable() {
        let config = Config::default();
        assert_eq!(
            config.gif_provider().expect("default provider"),
            huginn_gif::GifProvider::Klipy
        );
        assert_eq!(config.gif.content_filter, "medium");
        assert_eq!(config.gif.rating, "pg-13");
        assert!(config.gif.autoplay);
        assert!(config.gif.api_key.is_empty());

        let mut config = Config::default();
        config.gif.provider = "tenor".to_owned();
        assert!(matches!(
            config.gif_provider(),
            Err(ConfigError::InvalidGifProvider { .. })
        ));

        let mut config = Config::default();
        assert!(matches!(
            config.apply_env([(ENV_GIF_AUTOPLAY, "sometimes")]),
            Err(ConfigError::InvalidGifAutoplay { .. })
        ));
        config
            .apply_env([(ENV_GIF_AUTOPLAY, "yes")])
            .expect("boolean alias");
        assert!(config.gif.autoplay);

        let debug = format!(
            "{:?}",
            GifConfig {
                api_key: "super-secret-key".to_owned(),
                ..GifConfig::default()
            }
        );
        assert!(!debug.contains("super-secret-key"));
        assert!(debug.contains("<redacted>"));

        let mut config = Config::default();
        assert!(matches!(
            config.apply_env([(ENV_VOICE_SELF_MUTE, "sometimes")]),
            Err(ConfigError::InvalidVoiceFlag {
                field: "self_mute",
                ..
            })
        ));
        config
            .apply_env([(ENV_VOICE_SELF_MUTE, "yes")])
            .expect("voice boolean alias");
        assert!(config.voice.self_mute);
    }

    #[test]
    fn video_defaults_and_validation_are_stable() {
        let config = Config::default();
        assert_eq!(config.video.width, 1280);
        assert_eq!(config.video.height, 720);
        assert_eq!(config.video.fps, 30);
        assert_eq!(config.video.camera_bitrate_bps, 1_500_000);
        assert_eq!(config.video.screen_bitrate_bps, 2_500_000);
        assert!(!config.video.start_camera);
        assert!(!config.video.start_screen);

        let mut config = Config::default();
        assert!(matches!(
            config.apply_env([(ENV_VIDEO_FPS, "fast")]),
            Err(ConfigError::InvalidVideo { field: "fps", .. })
        ));
        assert!(matches!(
            config.apply_env([(ENV_VIDEO_SCREEN, "display")]),
            Err(ConfigError::InvalidVideo {
                field: "screen_source",
                ..
            })
        ));
        assert!(matches!(
            config.apply_env([(ENV_VIDEO_START_CAMERA, "sometimes")]),
            Err(ConfigError::InvalidVideo {
                field: "start_camera",
                ..
            })
        ));
        assert!(matches!(
            config.apply_env([(ENV_NOTIFICATIONS_DESKTOP, "sometimes")]),
            Err(ConfigError::InvalidNotificationFlag { .. })
        ));
    }

    #[test]
    fn discovery_flocks_are_validated_and_deduplicated() {
        let mut config = Config::default();
        assert!(config.flock_urls().expect("empty").is_empty());

        config.discovery.flocks = vec![
            "https://flock.example.test".to_owned(),
            "https://flock.example.test/".to_owned(),
            "  ".to_owned(),
            "http://127.0.0.1:8081".to_owned(),
        ];
        let urls = config.flock_urls().expect("valid");
        assert_eq!(urls.len(), 2);
        assert_eq!(urls[0].as_str(), "https://flock.example.test/");
        assert_eq!(urls[1].as_str(), "http://127.0.0.1:8081/");

        config.discovery.flocks = vec!["http://flock.example.test".to_owned()];
        assert!(matches!(
            config.flock_urls(),
            Err(ConfigError::InvalidFlockUrl { .. })
        ));
    }

    #[test]
    fn key_store_defaults_to_keychain_and_rejects_unknown_values() {
        let config = Config::default();
        assert_eq!(
            config.key_store_mode().expect("default key store"),
            KeyStoreMode::Keychain
        );

        let mut config = Config::default();
        config.security.key_store = "floppy".to_owned();
        assert!(matches!(
            config.key_store_mode(),
            Err(ConfigError::InvalidKeyStore { .. })
        ));
    }

    #[test]
    fn vault_file_lives_under_the_data_dir() {
        let paths = RuntimePaths::new(
            PathBuf::from("/tmp/config.toml"),
            PathBuf::from("/tmp/huginn-data"),
        );
        assert_eq!(
            paths.vault_file(),
            PathBuf::from("/tmp/huginn-data/vault.huginn")
        );
    }

    #[test]
    fn unknown_theme_is_rejected() {
        let config = Config {
            ui: UiConfig {
                theme: "solarized".to_owned(),
            },
            ..Config::default()
        };
        assert!(matches!(
            config.theme_mode(),
            Err(ConfigError::InvalidTheme { .. })
        ));
    }

    #[test]
    fn explicit_paths_are_preserved() {
        let paths = RuntimePaths::new(
            PathBuf::from("/tmp/config.toml"),
            PathBuf::from("/tmp/data"),
        );
        assert_eq!(paths.config_file, PathBuf::from("/tmp/config.toml"));
        assert_eq!(paths.data_dir, PathBuf::from("/tmp/data"));
    }

    #[test]
    fn discover_with_applies_both_overrides() {
        let paths = RuntimePaths::discover_with(
            Some(OsString::from("/tmp/huginn-config.toml")),
            Some(OsString::from("/tmp/huginn-data")),
        )
        .expect("paths");
        assert_eq!(paths.config_file, PathBuf::from("/tmp/huginn-config.toml"));
        assert_eq!(paths.data_dir, PathBuf::from("/tmp/huginn-data"));
    }
}
