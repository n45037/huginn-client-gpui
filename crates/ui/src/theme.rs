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

//! Theme tokens for the Huginn client.
//!
//! The theme is plain data so components never read I/O or global state. A
//! caller resolves the configured theme name once and passes the resulting
//! [`Theme`] down the view tree.

use gpui::{rgb, Rgba};

/// The supported color schemes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// The default dark palette.
    #[default]
    Dark,
    /// The light palette.
    Light,
}

impl ThemeMode {
    /// Returns the configuration name for this mode.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// Parses a configured theme name.
    ///
    /// The lookup is case-insensitive and trims surrounding whitespace.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
}

/// Named colors used by every `huginn-ui` component.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The active color scheme.
    pub mode: ThemeMode,
    /// The window and app background.
    pub background: Rgba,
    /// The deepest layer, behind the nest rail.
    pub rail: Rgba,
    /// Panels and cards that sit on the background.
    pub surface: Rgba,
    /// The main chat/content pane.
    pub content: Rgba,
    /// Surfaces under the pointer.
    pub surface_hover: Rgba,
    /// Hairline borders and dividers.
    pub border: Rgba,
    /// Primary text.
    pub text: Rgba,
    /// Secondary text such as timestamps and hints.
    pub text_muted: Rgba,
    /// Primary action color.
    pub accent: Rgba,
    /// Primary action color under the pointer.
    pub accent_hover: Rgba,
    /// Text and icons drawn on top of `accent`.
    pub accent_text: Rgba,
    /// Errors and destructive text.
    pub danger: Rgba,
    /// Solid destructive backgrounds.
    pub danger_solid: Rgba,
    /// Solid destructive backgrounds under the pointer.
    pub danger_solid_hover: Rgba,
    /// Success and online states.
    pub success: Rgba,
    /// Warnings and idle states.
    pub warning: Rgba,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    /// Resolves a configured mode name.
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    /// The default dark palette.
    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            background: rgb(0x1e1f22),
            rail: rgb(0x1a1b1e),
            surface: rgb(0x2b2d31),
            content: rgb(0x313338),
            surface_hover: rgb(0x35373c),
            border: rgb(0x3f4147),
            text: rgb(0xf2f3f5),
            text_muted: rgb(0xa3a6ad),
            accent: rgb(0x5865f2),
            accent_hover: rgb(0x4752c4),
            accent_text: rgb(0xffffff),
            danger: rgb(0xff6b6e),
            danger_solid: rgb(0xc03537),
            danger_solid_hover: rgb(0xa32c2e),
            success: rgb(0x23a55a),
            warning: rgb(0xf0b232),
        }
    }

    /// The light palette.
    pub fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            background: rgb(0xffffff),
            rail: rgb(0xe3e5e8),
            surface: rgb(0xf2f3f5),
            content: rgb(0xffffff),
            surface_hover: rgb(0xe6e8eb),
            border: rgb(0xd4d7dc),
            text: rgb(0x1e1f22),
            text_muted: rgb(0x5c5f66),
            accent: rgb(0x4752c4),
            accent_hover: rgb(0x3a43a3),
            accent_text: rgb(0xffffff),
            danger: rgb(0xc03537),
            danger_solid: rgb(0xc03537),
            danger_solid_hover: rgb(0xa32c2e),
            success: rgb(0x17803d),
            warning: rgb(0x9a6700),
        }
    }

    /// WCAG contrast ratio between two theme colors.
    pub fn contrast_ratio(foreground: Rgba, background: Rgba) -> f32 {
        let foreground = relative_luminance(foreground);
        let background = relative_luminance(background);
        let (lighter, darker) = if foreground >= background {
            (foreground, background)
        } else {
            (background, foreground)
        };
        (lighter + 0.05) / (darker + 0.05)
    }
}

/// WCAG 2 relative luminance for an sRGB color.
fn relative_luminance(color: Rgba) -> f32 {
    fn channel(value: f32) -> f32 {
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

impl gpui::Global for Theme {}

/// Installs the active theme into the GPUI app.
pub fn install(cx: &mut gpui::App, theme: Theme) {
    cx.set_global(theme);
}

/// Returns the active theme, falling back to the dark palette before startup
/// installs one.
pub fn active_theme(cx: &gpui::App) -> Theme {
    cx.try_global::<Theme>().copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_mode_round_trips_through_config_names() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            assert_eq!(ThemeMode::parse(mode.as_str()), Some(mode));
        }
    }

    #[test]
    fn theme_mode_parse_is_lenient_about_case_and_whitespace() {
        assert_eq!(ThemeMode::parse("  LIGHT "), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::parse("solarized"), None);
    }

    #[test]
    fn dark_palette_has_accessible_body_and_muted_text() {
        let theme = Theme::dark();
        assert!(Theme::contrast_ratio(theme.text, theme.background) >= 4.5);
        assert!(Theme::contrast_ratio(theme.text_muted, theme.background) >= 4.5);
    }

    #[test]
    fn light_palette_has_accessible_body_and_muted_text() {
        let theme = Theme::light();
        assert!(Theme::contrast_ratio(theme.text, theme.background) >= 4.5);
        assert!(Theme::contrast_ratio(theme.text_muted, theme.background) >= 4.5);
    }

    #[test]
    fn accent_text_is_readable_on_accent_in_both_modes() {
        for theme in [Theme::dark(), Theme::light()] {
            assert!(Theme::contrast_ratio(theme.accent_text, theme.accent) >= 4.5);
        }
    }

    #[test]
    fn body_text_is_readable_on_rail_sidebar_and_content() {
        for theme in [Theme::dark(), Theme::light()] {
            for surface in [theme.rail, theme.surface, theme.content] {
                assert!(
                    Theme::contrast_ratio(theme.text, surface) >= 4.5,
                    "body text fails contrast in {:?}",
                    theme.mode
                );
                assert!(
                    Theme::contrast_ratio(theme.text_muted, surface) >= 4.5,
                    "muted text fails contrast in {:?}",
                    theme.mode
                );
            }
        }
    }

    #[test]
    fn shell_layers_are_visibly_distinct() {
        for theme in [Theme::dark(), Theme::light()] {
            assert_ne!(theme.rail, theme.surface);
            assert_ne!(theme.surface, theme.content);
        }
    }

    #[test]
    fn for_mode_returns_the_named_palette() {
        assert_eq!(Theme::for_mode(ThemeMode::Dark), Theme::dark());
        assert_eq!(Theme::for_mode(ThemeMode::Light), Theme::light());
    }

    #[test]
    fn contrast_ratio_is_symmetric() {
        let theme = Theme::dark();
        let a = Theme::contrast_ratio(theme.text, theme.background);
        let b = Theme::contrast_ratio(theme.background, theme.text);
        assert!((a - b).abs() < f32::EPSILON);
    }
}
