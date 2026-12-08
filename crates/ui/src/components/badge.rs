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

//! A compact status or label badge.

use gpui::{div, prelude::*, App, RenderOnce, Rgba, SharedString, Window};

use crate::theme::{active_theme, Theme};

/// Semantic tone of a badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeTone {
    /// Neutral metadata.
    #[default]
    Neutral,
    /// A highlighted or current state.
    Accent,
    /// An error or destructive state.
    Danger,
}

/// Resolved colors for a badge tone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeStyle {
    /// Resting background.
    pub background: Rgba,
    /// Label color.
    pub text: Rgba,
    /// Optional border color.
    pub border: Option<Rgba>,
}

impl BadgeTone {
    /// Resolves the tone against a theme.
    pub fn resolve(self, theme: &Theme) -> BadgeStyle {
        match self {
            Self::Neutral => BadgeStyle {
                background: theme.surface_hover,
                text: theme.text_muted,
                border: None,
            },
            Self::Accent => BadgeStyle {
                background: theme.accent,
                text: theme.accent_text,
                border: None,
            },
            Self::Danger => BadgeStyle {
                background: theme.surface,
                text: theme.text,
                border: Some(theme.danger),
            },
        }
    }
}

/// A small rounded label.
#[derive(IntoElement)]
pub struct Badge {
    text: SharedString,
    tone: BadgeTone,
}

impl Badge {
    /// Creates a neutral badge.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            tone: BadgeTone::Neutral,
        }
    }

    /// Sets the semantic tone.
    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    /// The badge text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The badge tone.
    pub fn badge_tone(&self) -> BadgeTone {
        self.tone
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = active_theme(cx);
        let style = self.tone.resolve(&theme);

        let mut element = div()
            .px_2()
            .py_0p5()
            .rounded_full()
            .border_1()
            .bg(style.background)
            .text_xs()
            .text_color(style.text)
            .child(self.text);

        element = match style.border {
            Some(border) => element.border_color(border),
            None => element.border_color(style.background),
        };

        element
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_defaults_to_neutral() {
        let badge = Badge::new("C01");
        assert_eq!(badge.text(), "C01");
        assert_eq!(badge.badge_tone(), BadgeTone::Neutral);
    }

    #[test]
    fn tone_can_be_changed() {
        let badge = Badge::new("offline").tone(BadgeTone::Danger);
        assert_eq!(badge.badge_tone(), BadgeTone::Danger);
    }

    #[test]
    fn every_tone_is_readable_in_both_themes() {
        for theme in [Theme::dark(), Theme::light()] {
            for tone in [BadgeTone::Neutral, BadgeTone::Accent, BadgeTone::Danger] {
                let style = tone.resolve(&theme);
                assert!(
                    Theme::contrast_ratio(style.text, style.background) >= 4.5,
                    "{tone:?} fails contrast in {:?}",
                    theme.mode
                );
            }
        }
    }

    #[test]
    fn danger_tone_is_marked_with_the_danger_border() {
        let theme = Theme::dark();
        assert_eq!(BadgeTone::Danger.resolve(&theme).border, Some(theme.danger));
    }
}
