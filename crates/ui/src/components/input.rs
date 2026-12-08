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

//! Text input chrome.
//!
//! C01 provides the visual shell only: the value is supplied by the caller and
//! editing, selection, and IME handling land with the shell chunk. Keeping the
//! component presentational now avoids inventing an input model before the view
//! model exists.

use gpui::{div, prelude::*, px, App, RenderOnce, SharedString, Window};

use crate::theme::active_theme;

/// A single-line input shell.
#[derive(IntoElement)]
pub struct Input {
    value: SharedString,
    placeholder: SharedString,
    focused: bool,
}

impl Input {
    /// Creates an empty input with a placeholder.
    pub fn new(placeholder: impl Into<SharedString>) -> Self {
        Self {
            value: SharedString::default(),
            placeholder: placeholder.into(),
            focused: false,
        }
    }

    /// Sets the current value.
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    /// Marks the input as focused.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// The current value.
    pub fn current_value(&self) -> &str {
        &self.value
    }

    /// The placeholder shown when the value is empty.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Whether the input is focused.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// The text that should be painted: the value when present, otherwise the
    /// placeholder.
    pub fn display_text(&self) -> &str {
        if self.value.is_empty() {
            &self.placeholder
        } else {
            &self.value
        }
    }

    /// Whether the displayed text is the placeholder.
    pub fn is_showing_placeholder(&self) -> bool {
        self.value.is_empty()
    }
}

impl RenderOnce for Input {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = active_theme(cx);
        let showing_placeholder = self.is_showing_placeholder();
        let text_color = if showing_placeholder {
            theme.text_muted
        } else {
            theme.text
        };
        let border = if self.focused {
            theme.accent
        } else {
            theme.border
        };

        div()
            .flex()
            .items_center()
            .h(px(34.0))
            .w_full()
            .px_3()
            .rounded_md()
            .border_1()
            .border_color(border)
            .bg(theme.surface)
            .text_sm()
            .text_color(text_color)
            .child(self.display_text().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_value_shows_the_placeholder() {
        let input = Input::new("Search nests");
        assert_eq!(input.display_text(), "Search nests");
        assert!(input.is_showing_placeholder());
    }

    #[test]
    fn value_replaces_the_placeholder() {
        let input = Input::new("Search nests").value("huginn.example");
        assert_eq!(input.display_text(), "huginn.example");
        assert_eq!(input.current_value(), "huginn.example");
        assert!(!input.is_showing_placeholder());
    }

    #[test]
    fn focusing_only_changes_chrome() {
        let input = Input::new("Search").focused(true);
        assert!(input.is_focused());
        assert_eq!(input.display_text(), "Search");
    }
}
