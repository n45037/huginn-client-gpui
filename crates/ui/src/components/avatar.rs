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

//! Circular avatar with deterministic initials and color.

use gpui::{div, prelude::*, px, rgb, App, RenderOnce, Rgba, SharedString, Window};

/// Supported avatar sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarSize {
    /// 24 px, for dense lists.
    Small,
    /// 32 px, the default.
    #[default]
    Medium,
    /// 48 px, for profile headers.
    Large,
}

impl AvatarSize {
    /// The diameter in logical pixels.
    pub fn pixels(self) -> f32 {
        match self {
            Self::Small => 24.0,
            Self::Medium => 32.0,
            Self::Large => 48.0,
        }
    }
}

/// Fixed avatar background palette, chosen to keep white initials readable.
const AVATAR_COLORS: [Rgba; 6] = [
    avatar_color(0x4f46e5),
    avatar_color(0x7c3aed),
    avatar_color(0xbe185d),
    avatar_color(0xb45309),
    avatar_color(0x0f766e),
    avatar_color(0x4d7c0f),
];

/// Const equivalent of `gpui::rgb` for the avatar table.
const fn avatar_color(hex: u32) -> Rgba {
    let [_, r, g, b] = hex.to_be_bytes();
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

/// A user or nest avatar.
#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    size: AvatarSize,
}

impl Avatar {
    /// Creates a medium avatar.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            size: AvatarSize::Medium,
        }
    }

    /// Sets the avatar size.
    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }

    /// The display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The configured size.
    pub fn avatar_size(&self) -> AvatarSize {
        self.size
    }

    /// Up to two uppercase initials derived from the first and last words.
    ///
    /// Emoji and non-Latin scripts are preserved rather than transliterated.
    pub fn initials(&self) -> String {
        let words: Vec<&str> = self
            .name
            .split_whitespace()
            .filter(|word| !word.is_empty())
            .collect();

        let initial = |word: &str| {
            word.chars()
                .next()
                .and_then(|character| character.to_uppercase().next())
        };

        match words.as_slice() {
            [] => "?".to_owned(),
            [only] => initial(only)
                .map(String::from)
                .unwrap_or_else(|| "?".to_owned()),
            [first, .., last] => {
                let mut initials = String::new();
                if let Some(character) = initial(first) {
                    initials.push(character);
                }
                if let Some(character) = initial(last) {
                    initials.push(character);
                }
                if initials.is_empty() {
                    "?".to_owned()
                } else {
                    initials
                }
            }
        }
    }

    /// Deterministic background color for the display name.
    pub fn color(&self) -> Rgba {
        // FNV-1a keeps the mapping stable across runs and platforms.
        let hash = self
            .name
            .as_bytes()
            .iter()
            .fold(0x811c_9dc5_u32, |hash, byte| {
                (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
            });
        AVATAR_COLORS[(hash as usize) % AVATAR_COLORS.len()]
    }
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let diameter = self.size.pixels();
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(diameter))
            .rounded_full()
            .bg(self.color())
            .text_color(rgb(0xffffff))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(div().text_size(px(diameter * 0.375)).child(self.initials()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn two_words_yield_two_initials() {
        assert_eq!(Avatar::new("Ada Lovelace").initials(), "AL");
    }

    #[test]
    fn three_words_use_first_and_last() {
        assert_eq!(Avatar::new("Ada King Lovelace").initials(), "AL");
    }

    #[test]
    fn single_word_yields_one_initial() {
        assert_eq!(Avatar::new("Huginn").initials(), "H");
    }

    #[test]
    fn empty_name_yields_a_question_mark() {
        assert_eq!(Avatar::new("   ").initials(), "?");
    }

    #[test]
    fn unicode_names_are_preserved() {
        assert_eq!(Avatar::new("Артемий Федотов").initials(), "АФ");
    }

    #[test]
    fn color_is_deterministic_and_in_palette() {
        let avatar = Avatar::new("Ada Lovelace");
        assert_eq!(avatar.color(), Avatar::new("Ada Lovelace").color());
        assert!(AVATAR_COLORS.contains(&avatar.color()));
    }

    #[test]
    fn different_names_can_produce_different_colors() {
        let first = Avatar::new("Ada Lovelace").color();
        let second = Avatar::new("Grace Hopper").color();
        assert_ne!(first, second);
    }

    #[test]
    fn white_initials_stay_readable_on_every_palette_color() {
        for color in AVATAR_COLORS {
            assert!(
                Theme::contrast_ratio(rgb(0xffffff), color) >= 4.5,
                "avatar color {color:?} is too light"
            );
        }
    }

    #[test]
    fn sizes_map_to_expected_pixels() {
        assert_eq!(AvatarSize::Small.pixels(), 24.0);
        assert_eq!(AvatarSize::default().pixels(), 32.0);
        assert_eq!(AvatarSize::Large.pixels(), 48.0);
    }
}
